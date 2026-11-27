//! Versioned, reversible migrations with the `Schema` builder, run by a `Migrator`.
//!
//! ```sh
//! cargo run --example migrations
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

struct CreateWriters;

#[tideorm::async_trait::async_trait]
impl Migration for CreateWriters {
    fn version(&self) -> &str {
        "20260101_000001"
    }
    fn name(&self) -> &str {
        "create_writers"
    }
    async fn up(&self, schema: &mut Schema) -> tideorm::Result<()> {
        schema
            .create_table("writers", |t| {
                t.id();
                t.string("email").not_null().unique();
                t.string("name").not_null();
                t.timestamps();
            })
            .await
    }
    async fn down(&self, schema: &mut Schema) -> tideorm::Result<()> {
        schema.drop_table("writers").await
    }
}

struct CreateEssays;

#[tideorm::async_trait::async_trait]
impl Migration for CreateEssays {
    fn version(&self) -> &str {
        "20260101_000002"
    }
    fn name(&self) -> &str {
        "create_essays"
    }
    async fn up(&self, schema: &mut Schema) -> tideorm::Result<()> {
        schema
            .create_table("essays", |t| {
                t.id();
                t.foreign_id("writer_id")
                    .not_null()
                    .references("writers", "id")
                    .on_delete(ForeignKeyAction::Cascade);
                t.string("title").not_null();
                t.boolean("published").not_null().default(false);
                t.index(&["writer_id"]);
            })
            .await
    }
    async fn down(&self, schema: &mut Schema) -> tideorm::Result<()> {
        schema.drop_table("essays").await
    }
}

/// A later change to an existing table.
struct AddEssayViews;

#[tideorm::async_trait::async_trait]
impl Migration for AddEssayViews {
    fn version(&self) -> &str {
        "20260215_000001"
    }
    fn name(&self) -> &str {
        "add_essay_views"
    }
    async fn up(&self, schema: &mut Schema) -> tideorm::Result<()> {
        schema
            .alter_table("essays", |t| {
                t.big_integer("views").not_null().default(0);
                t.add_index(&["published", "views"]);
            })
            .await
    }
    async fn down(&self, schema: &mut Schema) -> tideorm::Result<()> {
        schema
            .alter_table("essays", |t| {
                t.drop_index("idx_essays_published_views");
                t.drop_column("views");
            })
            .await
    }
}

// The models that the migrated tables back.
#[tideorm::model(table = "writers")]
pub struct Writer {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub email: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[tideorm::model(table = "essays")]
pub struct Essay {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub writer_id: i64,
    pub title: String,
    pub published: bool,
    pub views: i64,
}

fn migrator() -> Migrator {
    // Registration order does not matter: migrations run in version order.
    Migrator::new()
        .add(AddEssayViews)
        .add(CreateWriters)
        .add(CreateEssays)
        // A ledger of its own, so this example never meets another one's entries.
        .migrations_table("example_migrations")
}

async fn print_status() -> tideorm::Result<()> {
    for status in migrator().status().await? {
        let state = if status.applied { "applied" } else { "pending" };
        println!("  {state:8} {} {}", status.version, status.name);
    }
    Ok(())
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    // No `sync`: the schema comes from the migrations alone. `connect_only()`
    // would also skip migrations registered on the config.
    TideConfig::init()
        .database(database_url())
        .connect()
        .await?;
    let db = require_db()?;
    // Undo whatever an earlier run on a server database left applied.
    migrator().reset().await?;

    section("Status before");
    print_status().await?;

    section("Pretend");
    // The statements a migration would run, collected in a rolled-back transaction.
    for statement in migrator().pretend("create_writers", true).await? {
        println!("  {statement}");
    }

    section("Run");
    // A lock keeps replicas booting together from applying a migration twice.
    let result = migrator().run_steps(2).await?;
    println!("{result}");
    assert_eq!(result.applied.len(), 2);
    let result = migrator().run().await?;
    assert_eq!(result.applied.len(), 1);
    assert!(!migrator().run().await?.has_applied()); // nothing left to do
    print_status().await?;

    let writer = Writer::create(Writer {
        email: "ada@example.com".into(),
        name: "Ada".into(),
        ..Default::default()
    })
    .await?;
    Essay::create(Essay {
        writer_id: writer.id,
        title: "Hello".into(),
        views: 3,
        ..Default::default()
    })
    .await?;
    assert!(db.catalog().tables().await?.contains(&"essays".to_string()));

    section("Rollback");
    // Undoes the migration applied last, by the ledger.
    let result = migrator().rollback().await?;
    println!("{result}");
    assert_eq!(result.rolled_back[0].name, "add_essay_views");
    let columns: Vec<String> = db
        .catalog()
        .columns("essays")
        .await?
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert!(!columns.contains(&"views".to_string()));

    section("Reset");
    migrator().reset().await?;
    assert!(
        !db.catalog()
            .tables()
            .await?
            .contains(&"writers".to_string())
    );
    print_status().await?;

    println!("\nmigrations: done");
    Ok(())
}
