//! The query builder: filters, OR groups, ordering, paging, chunks and aggregates.
//!
//! ```sh
//! cargo run --example queries
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "products")]
#[index("category")]
pub struct Product {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
    pub category: String,
    pub price_cents: i64,
    pub stock: i32,
    pub featured: bool,
    pub discontinued_at: Option<Timestamp>,
}

fn product(name: &str, category: &str, price_cents: i64, stock: i32, featured: bool) -> Product {
    Product {
        name: name.into(),
        category: category.into(),
        price_cents,
        stock,
        featured,
        ..Default::default()
    }
}

// A row shape no model has, read with `get_as`.
#[derive(Debug, serde::Deserialize)]
struct CategoryStock {
    category: String,
    products: i64,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Product>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    // `insert_all` writes the batch in as few statements as the backend allows.
    Product::insert_all(vec![
        product("Laptop", "electronics", 129_900, 5, true),
        product("Phone", "electronics", 79_900, 12, true),
        product("Cable", "electronics", 999, 300, false),
        product("Desk", "furniture", 34_900, 3, false),
        product("Chair", "furniture", 15_900, 0, true),
        product("Lamp", "home", 4_500, 40, false),
        product("Rug", "home", 12_000, 7, false),
    ])
    .await?;
    let mut lamp = Product::query()
        .where_eq(Product::NAME, "Lamp")
        .first_or_fail()
        .await?;
    lamp.discontinued_at = Some(Timestamp::now());
    lamp.update().await?;

    section("Filters");
    // Typed columns (`Product::PRICE_CENTS`) are checked by the compiler, values included.
    let affordable = Product::query()
        .where_eq(Product::CATEGORY, "electronics")
        .where_lt(Product::PRICE_CENTS, 100_000)
        .order_asc(Product::PRICE_CENTS)
        .get()
        .await?;
    let names: Vec<&str> = affordable.iter().map(|p| p.name.as_str()).collect();
    println!("electronics under $1000: {names:?}");
    assert_eq!(names, ["Cable", "Phone"]);

    let count = Product::query()
        .where_in(Product::CATEGORY, ["furniture", "home"])
        .where_between(Product::STOCK, 1, 10)
        .where_null(Product::DISCONTINUED_AT)
        .count()
        .await?;
    assert_eq!(count, 2); // Desk and Rug

    // `where_contains` escapes `%` and `_`, so it is safe for user input.
    assert!(
        Product::query()
            .where_contains(Product::NAME, "apt")
            .exists()
            .await?
    );
    // A typed condition: the value must have the column's type.
    let out_of_stock = Product::query()
        .where_col(Product::columns.stock.lte(0))
        .count()
        .await?;
    assert_eq!(out_of_stock, 1);

    section("OR groups");
    // WHERE featured = false AND (category = 'home' OR price_cents < 1000)
    let either = Product::query()
        .where_eq(Product::FEATURED, false)
        .where_any(|g| {
            g.where_eq(Product::CATEGORY, "home")
                .where_lt(Product::PRICE_CENTS, 1_000)
        })
        .count()
        .await?;
    assert_eq!(either, 3); // Cable, Lamp, Rug

    // Every `or_where_*` joins one OR group, ANDed with the other filters.
    let shorthand = Product::query()
        .where_eq(Product::FEATURED, false)
        .or_where_eq(Product::CATEGORY, "home")
        .or_where_lt(Product::PRICE_CENTS, 1_000)
        .count()
        .await?;
    assert_eq!(shorthand, either);

    // Branches that are ANDs: `or_where_*` starts one, `and_where_*` adds to it.
    // WHERE (category = 'electronics' AND featured) OR (category = 'home' AND stock > 10)
    let branches = Product::query()
        .begin_or()
        .or_where_eq(Product::CATEGORY, "electronics")
        .and_where_eq(Product::FEATURED, true)
        .or_where_eq(Product::CATEGORY, "home")
        .and_where_gt(Product::STOCK, 10)
        .end_or()
        .pluck(Product::NAME)
        .await?;
    assert_eq!(branches.len(), 3); // Laptop, Phone, Lamp

    section("Filters from a request");
    // `when` and `when_some` keep the chain going when a parameter is absent.
    let search: Option<&str> = Some("a");
    let only_featured = true;
    let matching = Product::query()
        .when_some(search, |q, text| q.where_contains(Product::NAME, text))
        .when(only_featured, |q| q.where_eq(Product::FEATURED, true))
        // `sort` takes a request's sort string; every column is checked.
        .sort("-price_cents,name")
        .pluck(Product::NAME)
        .await?;
    println!("featured matching 'a': {matching:?}");
    assert_eq!(matching, ["Laptop", "Chair"]);

    // A fragment of filters to reuse across queries.
    let in_stock = Product::query()
        .where_gt(Product::STOCK, 0)
        .where_null(Product::DISCONTINUED_AT)
        .consolidate();
    let cheapest: Option<String> = Product::query()
        .apply(&in_stock)
        .order_asc(Product::PRICE_CENTS)
        .value(Product::NAME)
        .await?;
    assert_eq!(cheapest.as_deref(), Some("Cable"));

    section("Pages");
    let page = Product::query()
        .order_asc(Product::ID)
        .paginate(2, 3)
        .await?;
    println!(
        "page {} of {}, {} products in all, next page: {}",
        page.page,
        page.last_page(),
        page.total,
        page.has_next_page()
    );
    assert_eq!((page.items.len(), page.last_page()), (3, 3));

    // Cursor pages cost the same however deep they go: no OFFSET, no count.
    let mut cursor: Option<String> = None;
    let mut seen = 0;
    loop {
        let page = Product::query()
            .order_asc(Product::ID)
            .cursor_paginate(3, cursor.as_deref())
            .await?;
        seen += page.items.len();
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(seen, 7);

    // `chunk` walks a large result by primary key, one batch in memory at a time.
    let mut units = 0;
    let mut batches = Product::query().chunks(2)?;
    while let Some(batch) = batches.next().await? {
        units += batch.iter().map(|p| i64::from(p.stock)).sum::<i64>();
    }
    assert_eq!(units, 367);

    section("Aggregates and grouping");
    let total: i64 = Product::query().sum(Product::PRICE_CENTS).await?;
    let priciest: Option<i64> = Product::query().max(Product::PRICE_CENTS).await?;
    let average: Option<f64> = Product::query().avg(Product::STOCK).await?;
    println!(
        "total ${:.2}, priciest ${:.2}",
        total as f64 / 100.0,
        priciest.unwrap_or(0) as f64 / 100.0
    );
    assert_eq!(total, 278_099);
    assert!(average.is_some_and(|stock| stock > 50.0));

    // Several aggregates over the same rows, in one statement.
    let (featured, featured_stock): (u64, i64) = Product::query()
        .where_eq(Product::FEATURED, true)
        .aggregates(&[Aggregate::count(), Aggregate::sum("stock")])
        .await?;
    assert_eq!((featured, featured_stock), (3, 17));

    let by_category: Vec<CategoryStock> = Product::query()
        .select_raw("category, COUNT(*) AS products")
        .group_by(Product::CATEGORY)
        .having(Aggregate::count().gte(2))
        .order_asc(Product::CATEGORY)
        .get_as()
        .await?;
    println!("{by_category:?}");
    assert_eq!(by_category.len(), 3);
    assert_eq!(
        (by_category[0].category.as_str(), by_category[0].products),
        ("electronics", 3)
    );

    section("Inspecting a query");
    // The statement a query will run, for the backend it runs on, values written in.
    let query = Product::query()
        .where_eq(Product::CATEGORY, "home")
        .order_desc(Product::PRICE_CENTS)
        .limit(5);
    println!("{}", query.build_sql_preview());

    println!("\nqueries: done");
    Ok(())
}
