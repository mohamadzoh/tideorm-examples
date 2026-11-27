//! Writing many rows at once: batch inserts, upserts, filtered updates and deletes.
//!
//! ```sh
//! cargo run --example batch_writes
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "inventory_items")]
#[unique_index("sku")]
pub struct Item {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub sku: String,
    pub name: String,
    pub stock: i32,
    pub price_cents: i64,
    pub supplier: Option<String>,
    pub attributes: JsonValue,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn item(sku: &str, name: &str, stock: i32, price_cents: i64) -> Item {
    Item {
        sku: sku.into(),
        name: name.into(),
        stock,
        price_cents,
        attributes: json!({ "color": "black" }),
        ..Default::default()
    }
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Item>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    section("Insert many");
    // Every model is validated first; the stored rows come back in input order,
    // keys and timestamps filled in.
    let items = Item::insert_all(vec![
        item("KB-1", "Keyboard", 10, 4_999),
        item("MS-1", "Mouse", 25, 1_999),
        item("MN-1", "Monitor", 4, 19_900),
    ])
    .await?;
    println!(
        "inserted keys {:?}",
        items.iter().map(|i| i.id).collect::<Vec<_>>()
    );
    assert!(items.windows(2).all(|pair| pair[0].id < pair[1].id));

    section("Upserts");
    // Insert, or update the row the unique key names. The conflict columns must be
    // covered by a unique index; only the listed columns are overwritten.
    let restocked = Item::on_conflict([Item::columns.sku])
        .update_columns((Item::STOCK, Item::UPDATED_AT))
        .insert(item("KB-1", "Renamed keyboard", 40, 1))
        .await?;
    assert_eq!((restocked.id, restocked.stock), (items[0].id, 40));
    assert_eq!(restocked.name, "Keyboard"); // not in the update set

    // `do_nothing` keeps the stored row and returns it: "insert unless it exists".
    let kept = Item::on_conflict([Item::columns.sku])
        .do_nothing()
        .insert(item("MS-1", "Other", 0, 0))
        .await?;
    assert_eq!(kept.stock, 25);

    // `insert_or_update` overwrites every column but the conflict columns and `created_at`.
    let cable =
        Item::insert_or_update(item("CB-1", "Cable", 100, 499), [Item::columns.sku]).await?;
    assert_eq!(Item::count().await?, 4);

    section("Update many");
    // One UPDATE for every row the filter matches: no hooks, validation or timestamps.
    let changed = Item::update_all()
        .increment(Item::STOCK, 5)
        .set(Item::UPDATED_AT, Utc::now())
        .where_lt(Item::STOCK, 20)
        .execute()
        .await?;
    assert_eq!(changed, 1); // only the monitor had fewer than 20

    // `coalesce` writes only where the column is NULL, so a backfill is safe to re-run.
    Item::update_all()
        .coalesce(Item::SUPPLIER, "Acme")
        .where_gt(Item::ID, 0)
        .execute()
        .await?;
    let suppliers = Item::query()
        .where_eq(Item::SUPPLIER, "Acme")
        .count()
        .await?;
    assert_eq!(suppliers, 4);

    // Arithmetic and JSON paths are computed by the database.
    Item::update_all()
        .multiply(Item::PRICE_CENTS, 2.0)
        .json_set(Item::ATTRIBUTES, "$.on_sale", true)
        .where_eq(Item::SKU, "CB-1")
        .execute()
        .await?;
    let cable = cable.reload().await?;
    println!(
        "cable now costs {} cents, attributes {}",
        cable.price_cents, cable.attributes
    );
    assert_eq!(cable.price_cents, 998);
    assert_eq!(cable.attributes["on_sale"], true);

    // A query's filters become the UPDATE's.
    Item::query()
        .where_gte(Item::STOCK, 100)
        .update_all()
        .set(Item::NAME, "Cable (bulk)")
        .execute()
        .await?;

    // PostgreSQL and SQLite can return the rows an update wrote.
    if require_db()?.backend().supports_returning() {
        let marked = Item::update_all()
            .decrement(Item::STOCK, 1)
            .where_eq(Item::SKU, "MN-1")
            .execute_returning()
            .await?;
        assert_eq!(marked[0].stock, 8);
    }

    section("Safety guards");
    // A bulk update or delete with no filter, or one that is always true, is
    // refused before it reaches the database.
    let refused = Item::update_all().set(Item::STOCK, 0).execute().await;
    println!("unfiltered update: {}", refused.unwrap_err());
    let refused = Item::query().delete().await;
    assert!(refused.is_err());

    let removed = Item::query().where_like(Item::SKU, "C%").delete().await?;
    assert_eq!(removed, 1);
    // Emptying a table is a call of its own.
    assert_eq!(Item::delete_all().await?, 3);

    println!("\nbatch_writes: done");
    Ok(())
}
