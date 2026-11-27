//! Field validation rules and the callbacks that run around every write.
//!
//! ```sh
//! cargo run --example validation_and_callbacks
//! ```

use std::sync::atomic::{AtomicUsize, Ordering};
use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

fn not_reserved(name: &str) -> Result<(), String> {
    match name {
        "admin" | "root" => Err(format!("'{name}' is reserved")),
        _ => Ok(()),
    }
}

// Rules are checked before every create, update, save, batch insert and upsert;
// a model that breaks one never reaches the database.
#[tideorm::model(table = "members")]
#[unique_index("email")]
pub struct Member {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    #[validate(required, email)]
    pub email: String,
    #[validate(min_length = 3, max_length = 20, alphanumeric, custom = "not_reserved")]
    pub username: String,
    #[validate(range(13, 120))]
    pub age: i32,
    #[validate(url)]
    pub website: Option<String>,
    pub locked: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

static CREATED: AtomicUsize = AtomicUsize::new(0);

// Hooks live in the `Callbacks` impl; one in an inherent `impl Member` is never called.
impl Callbacks for Member {
    // Runs before the rules, so what it normalizes is validated.
    fn before_validation(&mut self) -> tideorm::Result<()> {
        self.email = self.email.trim().to_lowercase();
        Ok(())
    }

    // Hooks are synchronous and cannot query: queue follow-up work here.
    fn after_create(&self) -> tideorm::Result<()> {
        CREATED.fetch_add(1, Ordering::SeqCst);
        println!("welcome email queued for {}", self.email);
        Ok(())
    }

    // An `Err` from a `before_*` hook stops the write.
    fn before_delete(&self) -> tideorm::Result<()> {
        if self.locked {
            return Err(Error::validation(
                "locked",
                "locked members cannot be deleted",
            ));
        }
        Ok(())
    }
}

fn member(email: &str, username: &str, age: i32) -> Member {
    Member {
        email: email.into(),
        username: username.into(),
        age,
        ..Default::default()
    }
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Member>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    section("Checking a model");
    let mut bad = member("not-an-email", "x!", 9);
    bad.website = Some("ftp://example.com".into());
    // `validate()` collects every failure at once, in field order.
    let errors = bad.validate().unwrap_err();
    for (field, message) in errors.errors() {
        println!("  {field}: {message}");
    }
    assert_eq!(errors.len(), 4); // email, username, age, website
    assert!(member("ok@example.com", "admin", 30).validate().is_err()); // the custom rule

    section("Writes validate first");
    let error = Member::create(member("a@example.com", "ab", 30))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Validation { .. }));
    // `validation_errors()` gives a form its failures, field by field.
    let username_errors = error
        .validation_errors()
        .map(|e| e.field_errors("username"));
    println!("{username_errors:?}");
    assert_eq!(Member::count().await?, 0);

    // `before_validation` trimmed and lowercased the address before the `email` rule ran.
    let ada = Member::create(member("  Ada@Example.COM ", "ada", 36)).await?;
    assert_eq!(ada.email, "ada@example.com");
    assert_eq!(CREATED.load(Ordering::SeqCst), 1);

    // A batch insert names the model that failed, and writes none of them.
    let error = Member::insert_all(vec![
        member("b@example.com", "bea", 20),
        member("c@example.com", "c", 20),
    ])
    .await
    .unwrap_err();
    println!("batch: {error}");
    assert_eq!(Member::count().await?, 1);

    section("Timestamps");
    let mut ada = Member::find_or_fail(ada.id).await?;
    let created = ada.created_at;
    ada.age = 37;
    let ada = ada.update().await?;
    // `created_at` is kept; `updated_at` moves with every update that writes a change.
    assert_eq!(ada.created_at, created);
    assert!(ada.updated_at >= created);

    section("Hooks that refuse");
    let mut grace = Member::create(member("grace@example.com", "grace", 40)).await?;
    grace.locked = true;
    let grace = grace.update().await?;
    let id = grace.id;
    let refused = grace.delete().await.unwrap_err();
    println!("delete refused: {refused}");
    assert!(Member::exists(id).await?);

    // Batch writes skip hooks and validation alike: they are for trusted bulk work.
    Member::update_all()
        .set(Member::LOCKED, false)
        .where_eq(Member::ID, id)
        .execute()
        .await?;
    assert_eq!(Member::destroy(id).await?, 1);

    println!("\nvalidation_and_callbacks: done");
    Ok(())
}
