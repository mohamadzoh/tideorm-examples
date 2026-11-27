//! Create, read, update and delete the rows of one model.
//!
//! ```sh
//! cargo run --example crud
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

// A model is a plain struct. `hidden` leaves a field out of the JSON a client gets.
#[tideorm::model(table = "users", hidden = "password_hash")]
#[unique_index("email")]
pub struct User {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub email: String,
    pub name: String,
    pub password_hash: String,
    pub active: bool,
    // An `Option` field is a nullable column.
    pub bio: Option<String>,
    // Fields with these names are stamped by every create and update.
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<User>()
        // Create the table from the model, emptied on every run. For development
        // only: deployed schemas come from migrations (see the `migrations` example).
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    section("Create");
    // An auto-increment key left at 0 is numbered by the database, and the stored
    // row comes back with it and its timestamps.
    let ada = User::create(User {
        email: "ada@example.com".into(),
        name: "Ada".into(),
        password_hash: "$argon2id$not-a-real-hash".into(),
        active: true,
        ..Default::default()
    })
    .await?;
    println!("created user #{} at {}", ada.id, ada.created_at);
    assert!(ada.id > 0);

    // `save()` inserts a model that is not stored yet and updates one that is.
    let grace = User {
        email: "grace@example.com".into(),
        name: "Grace".into(),
        active: false,
        ..Default::default()
    };
    assert!(grace.is_new());
    let grace = grace.save().await?;
    assert!(!grace.is_new());

    section("Read");
    let found = User::find(ada.id).await?; // Option<User>
    assert_eq!(found.map(|user| user.name), Some("Ada".to_string()));

    // `find_or_fail` turns a missing row into `Error::NotFound`.
    let missing = User::find_or_fail(999).await.unwrap_err();
    println!("find_or_fail(999): {missing}");
    assert!(matches!(missing, Error::NotFound { .. }));

    assert!(User::exists(grace.id).await?);
    assert_eq!(User::count().await?, 2);
    let page = User::paginate(1, 10).await?;
    println!(
        "page {} of {}: {} users",
        page.page,
        page.last_page(),
        page.items.len()
    );
    assert_eq!(page.total, 2);

    section("Update");
    let mut user = User::find_or_fail(ada.id).await?;
    user.name = "Ada Lovelace".into();
    user.bio = Some("Wrote the first published program".into());
    // `update()` writes only the columns that changed since this row was read
    // (`name`, `bio` and `updated_at` here), so another writer's change to a
    // column this code did not touch survives.
    let user = user.update().await?;
    println!("renamed to {}, updated at {}", user.name, user.updated_at);
    assert_eq!(user.name, "Ada Lovelace");
    assert!(user.updated_at >= ada.updated_at);

    // `reload()` reads the row again; the copy in hand is left as it is.
    let fresh = user.reload().await?;
    assert_eq!(fresh.bio, user.bio);

    section("JSON for a client");
    // `try_to_json` leaves hidden fields out; plain serde would include them.
    let json = user.try_to_json(None)?;
    println!("{json}");
    assert!(json.get("password_hash").is_none());
    assert_eq!(json["name"], "Ada Lovelace");

    section("Delete");
    assert_eq!(grace.delete().await?, 1); // rows deleted
    assert_eq!(User::destroy(user.id).await?, 1); // by key, callbacks included
    // A query delete needs a filter; `User::delete_all()` empties the table on purpose.
    let gone = User::query().where_eq(User::ACTIVE, true).delete().await?;
    assert_eq!(gone, 0);
    assert_eq!(User::count().await?, 0);

    println!("\ncrud: done");
    Ok(())
}
