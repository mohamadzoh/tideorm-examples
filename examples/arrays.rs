//! Array columns: the same filters and in-place updates on PostgreSQL's native
//! arrays and on the JSON arrays MySQL, MariaDB and SQLite keep lists in.
//!
//! ```sh
//! cargo run --example arrays
//! EXAMPLES_DATABASE_URL=postgres://localhost/examples cargo run --example arrays
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

// PostgreSQL: native `TEXT[]` and `INT4[]` columns.
#[tideorm::model(table = "pg_recipes")]
pub struct PgRecipe {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
    pub tags: Vec<String>,
    pub ratings: Vec<i32>,
}

// MySQL, MariaDB and SQLite have no array type: a list lives in a JSON column.
// (On PostgreSQL, filter a JSON column's arrays with `where_json_contains`.)
#[tideorm::model(table = "json_recipes")]
pub struct JsonRecipe {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
    pub tags: JsonValue,
    pub ratings: JsonValue,
}

const RECIPES: [(&str, &[&str]); 3] = [
    ("Pancakes", &["breakfast", "sweet", "vegetarian"]),
    ("Shakshuka", &["breakfast", "savory", "vegetarian"]),
    ("Ramen", &["dinner", "savory"]),
];

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    let url = database_url();
    let native = DatabaseType::from_url(&url).is_some_and(|db| db.supports_arrays());
    let config = TideConfig::init().database(url).sync(true).force_sync(true);

    if native {
        println!("native arrays (PostgreSQL)");
        config.models::<PgRecipe>().connect().await?;
        let rows = RECIPES.map(|(name, tags)| PgRecipe {
            name: name.into(),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            ratings: vec![4, 5],
            ..Default::default()
        });
        PgRecipe::insert_all(rows.to_vec()).await?;
        tour::<PgRecipe>().await?;
    } else {
        println!("JSON arrays");
        config.models::<JsonRecipe>().connect().await?;
        let rows = RECIPES.map(|(name, tags)| JsonRecipe {
            name: name.into(),
            tags: json!(tags),
            ratings: json!([4, 5]),
            ..Default::default()
        });
        JsonRecipe::insert_all(rows.to_vec()).await?;
        tour::<JsonRecipe>().await?;
    }

    println!("\narrays: done");
    Ok(())
}

/// The same calls on either kind of array, following PostgreSQL's operators.
/// Code generic over the model names its columns as strings.
async fn tour<M: Model>() -> tideorm::Result<()> {
    let names = |query: QueryBuilder<M>| query.order_asc("id").pluck::<String>("name");

    section("Filters");
    // Holds every value given (@>).
    let found = names(M::query().where_array_contains("tags", ["breakfast", "savory"])).await?;
    assert_eq!(found, ["Shakshuka"]);
    // Holds at least one (&&).
    let found = names(M::query().where_array_overlaps("tags", ["sweet", "dinner"])).await?;
    assert_eq!(found, ["Pancakes", "Ramen"]);
    // Holds nothing else (<@).
    let found =
        names(M::query().where_array_contained_by("tags", ["dinner", "savory", "spicy"])).await?;
    assert_eq!(found, ["Ramen"]);

    section("In-place updates");
    // Changed in the database, so another writer's change to the rest is kept.
    let changed = M::update_all()
        .where_array_contains("tags", ["vegetarian"])
        .array_append("tags", "meat-free")
        .execute()
        .await?;
    assert_eq!(changed, 2);
    M::update_all()
        .where_eq("name", "Ramen")
        .array_remove("tags", "savory")
        .array_append("ratings", 3)
        .execute()
        .await?;
    let ramen = M::query()
        .where_eq("name", "Ramen")
        .select(["tags", "ratings"])
        .get_json()
        .await?;
    println!("ramen: {}", ramen[0]);
    assert_eq!(ramen[0]["tags"], json!(["dinner"]));
    assert_eq!(ramen[0]["ratings"], json!([4, 5, 3]));
    Ok(())
}
