//! Finding models by their source path, creating their tables with schema sync,
//! reading the catalog, and exporting the schema to a SQL file.
//!
//! ```sh
//! cargo run --example schema_sync
//! ```

mod models;

use models::catalog::CatalogProduct;
use models::inventory::WarehouseStock;
use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

// Compiled into the program but outside `models/`, so the pattern below leaves it out.
#[tideorm::model(table = "scratch_notes")]
pub struct ScratchNote {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub body: String,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    section("The SQL sync would run");
    // Rendered for any backend, without connecting.
    let ddl = SchemaGenerator::new(DatabaseType::Postgres)
        .add_model::<WarehouseStock>()
        .generate();
    println!("{ddl}");

    section("Discovery and sync");
    let schema_file = std::env::temp_dir().join("tideorm-example-schema.sql");
    TideConfig::init()
        .database(database_url())
        // Every model written in a file under `models/`. A model registers only
        // when its file is compiled, so the files still need their `mod` lines.
        .models_matching("examples/schema_sync/models/**/*.rs")
        // Creates missing tables, columns and indexes; never drops or changes one.
        .sync(true)
        // Development only: drops the registered tables first. It refuses to run
        // where TIDEORM_ENV is `production`.
        .force_sync(true)
        // Write the database's schema to a file worth committing and diffing.
        .schema_file(schema_file.display().to_string())
        .connect()
        .await?;

    let db = require_db()?;
    let tables = db.catalog().tables().await?;
    println!("tables: {tables:?}");
    assert!(tables.iter().any(|t| t == "catalog_products"));
    assert!(tables.iter().any(|t| t == "warehouse_stock"));
    assert!(!tables.iter().any(|t| t == "scratch_notes"));

    section("The catalog");
    for column in db.catalog().columns("catalog_products").await? {
        println!(
            "  {:12} {:20} null: {:5} default: {:?}",
            column.name, column.data_type, column.nullable, column.default
        );
    }
    let indexes = db.catalog().indexes("warehouse_stock").await?;
    let location = indexes
        .iter()
        .find(|i| i.name == "idx_stock_location")
        .expect("sync created the index");
    assert_eq!(location.columns, ["warehouse", "aisle"]);

    let product = CatalogProduct::create(CatalogProduct {
        sku: "CP-1".into(),
        name: "Chair".into(),
        category: "furniture".into(),
        price_cents: 4_900,
        listed: true,
        ..Default::default()
    })
    .await?;
    WarehouseStock::create(WarehouseStock {
        product_id: product.id,
        warehouse: "north".into(),
        aisle: 4,
        quantity: 12,
        ..Default::default()
    })
    .await?;

    section("Schema export");
    let exported = std::fs::read_to_string(&schema_file)?;
    for line in exported.lines().take(12) {
        println!("  {line}");
    }
    assert!(exported.contains("warehouse_stock"));
    let _ = std::fs::remove_file(&schema_file);

    println!("\nschema_sync: done");
    Ok(())
}
