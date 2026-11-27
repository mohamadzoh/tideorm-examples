//! Seeds: data a database starts with, run once each and recorded in a ledger.
//!
//! ```sh
//! cargo run --example seeding
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "seed_roles")]
#[unique_index("name")]
pub struct Role {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
}

#[tideorm::model(table = "seed_users")]
pub struct User {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub email: String,
    pub role_id: i64,
}

const ROLES: [&str; 3] = ["admin", "editor", "viewer"];

struct RoleSeeder;

#[tideorm::async_trait::async_trait]
impl Seed for RoleSeeder {
    fn name(&self) -> &str {
        "role_seeder"
    }

    async fn run(&self, _db: &Database) -> tideorm::Result<()> {
        let roles = ROLES.map(|name| Role {
            name: name.into(),
            ..Default::default()
        });
        Role::insert_all(roles.to_vec()).await?;
        Ok(())
    }

    // What `rollback` and `reset` undo.
    async fn rollback(&self, _db: &Database) -> tideorm::Result<()> {
        Role::query().where_in(Role::NAME, ROLES).delete().await?;
        Ok(())
    }
}

struct AdminSeeder;

#[tideorm::async_trait::async_trait]
impl Seed for AdminSeeder {
    fn name(&self) -> &str {
        "admin_seeder"
    }

    // Runs after the roles exist, whatever order the seeds were added in.
    fn depends_on(&self) -> Vec<&str> {
        vec!["role_seeder"]
    }

    async fn run(&self, _db: &Database) -> tideorm::Result<()> {
        let admin = Role::query()
            .where_eq(Role::NAME, "admin")
            .first_or_fail()
            .await?;
        User::create(User {
            email: "admin@example.com".into(),
            role_id: admin.id,
            ..Default::default()
        })
        .await?;
        Ok(())
    }

    async fn rollback(&self, _db: &Database) -> tideorm::Result<()> {
        User::query()
            .where_eq(User::EMAIL, "admin@example.com")
            .delete()
            .await?;
        Ok(())
    }
}

fn seeder() -> Seeder {
    Seeder::new().add(AdminSeeder).add(RoleSeeder)
}

async fn print_status() -> tideorm::Result<()> {
    for status in seeder().status().await? {
        println!("  {:14} executed: {}", status.name, status.executed);
    }
    Ok(())
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<(Role, User)>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    // Clear the ledger an earlier run on a server database left behind.
    seeder().reset().await?;

    section("Run");
    // A lock keeps replicas booting together from running a seed twice.
    let result = seeder().run().await?;
    println!("{result}");
    assert_eq!(result.executed.len(), 2);
    assert_eq!(Role::count().await?, 3);
    assert_eq!(User::count().await?, 1);
    print_status().await?;

    // Seeds the ledger records are skipped.
    assert!(seeder().run().await?.executed.is_empty());
    assert_eq!(Role::count().await?, 3);

    section("Rollback");
    // Undoes the seed recorded last: the admin, which ran after the roles.
    seeder().rollback().await?;
    assert_eq!((Role::count().await?, User::count().await?), (3, 0));
    // `run_seed` runs one seed by name, once the seeds it depends on have run.
    seeder().run_seed("admin_seeder").await?;
    assert_eq!(User::count().await?, 1);

    section("Refresh");
    // Reset then run: undo every seed and run them all again.
    seeder().refresh().await?;
    assert_eq!((Role::count().await?, User::count().await?), (3, 1));
    print_status().await?;

    // Seeds can also run at startup: `TideConfig::init().seed(RoleSeeder).run_seeds(true)`.
    println!("\nseeding: done");
    Ok(())
}
