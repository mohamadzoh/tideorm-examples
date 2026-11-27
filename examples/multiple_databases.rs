//! Several databases at once: per-query handles, scoped blocks, pinned sessions and pool status.
//!
//! ```sh
//! cargo run --example multiple_databases
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "tenant_notes")]
pub struct Note {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub body: String,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    // The global database: what model calls use when they name none.
    TideConfig::init()
        .database(database_url())
        .models::<Note>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    let main_db = require_db()?;
    // `server()` names a compatible server, such as CockroachDB or TiDB.
    println!(
        "main database: {:?}, server: {:?}",
        main_db.backend(),
        main_db.server()
    );

    // A second database beside it: here a tenant's own SQLite file.
    let path = std::env::temp_dir().join("tideorm-example-tenant.db");
    let _ = std::fs::remove_file(&path);
    let tenant = Database::connect(&format!("sqlite://{}?mode=rwc", path.display())).await?;
    tenant.sync().await?; // the registered models' tables, on this database

    Note::create(Note {
        body: "on the main database".into(),
        ..Default::default()
    })
    .await?;

    section("One call at a time");
    let created = Note {
        body: "for the tenant".into(),
        ..Default::default()
    };
    let created = tenant.scope(Note::create(created)).await?;
    assert!(Note::find_with(created.id, &tenant).await?.is_some());
    assert_eq!(Note::query_with(&tenant).count().await?, 1);

    section("A scoped block");
    // Every call inside that names no database runs on the scope's.
    let tenant_count = tenant
        .scope(async {
            Note::create(Note {
                body: "also for the tenant".into(),
                ..Default::default()
            })
            .await?;
            assert_eq!(Database::current()?.backend(), DatabaseType::SQLite);
            Note::count().await
        })
        .await?;
    assert_eq!(tenant_count, 2);
    assert_eq!(Note::count().await?, 1); // the main database is untouched

    // A transaction on one database; a call naming the other keeps to its own.
    tenant
        .transaction(async |_tx| {
            Note::create(Note {
                body: "in the tenant's transaction".into(),
                ..Default::default()
            })
            .await?;
            assert_eq!(Note::query_with(&main_db).count().await?, 1);
            Ok(())
        })
        .await?;
    assert_eq!(Note::query_with(&tenant).count().await?, 3);

    section("A pinned session");
    // One connection of its own, so what a statement sets for its session holds
    // for the next one: here a temporary table only this connection sees.
    let session = tenant.pin_session().await?;
    session
        .exec_raw("CREATE TEMPORARY TABLE scratch (n INTEGER)")
        .await?;
    session
        .exec_raw("INSERT INTO scratch (n) VALUES (1), (2)")
        .await?;
    let rows = session
        .query_raw_json("SELECT COUNT(*) AS n FROM scratch")
        .await?;
    assert_eq!(rows[0]["n"], 2);
    session.close().await?;

    section("Health");
    tenant.ping().await?;
    let status = main_db.pool_status()?;
    println!(
        "main pool: {} open, {} idle, {} in use of {}",
        status.size,
        status.idle,
        status.in_use(),
        status.max_connections
    );

    tenant.close().await?;
    let _ = std::fs::remove_file(&path);
    println!("\nmultiple_databases: done");
    Ok(())
}
