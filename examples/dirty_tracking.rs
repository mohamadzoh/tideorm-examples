//! Dirty tracking: what changed since a row was read, and updates that write only that.
//!
//! ```sh
//! cargo run --example dirty_tracking
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "tracked_profiles")]
pub struct Profile {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub display_name: String,
    pub email: String,
    pub logins: i32,
    pub updated_at: DateTime<Utc>,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Profile>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    let created = Profile::create(Profile {
        display_name: "Ada".into(),
        email: "ada@example.com".into(),
        ..Default::default()
    })
    .await?;

    section("What changed");
    // Every model TideORM reads or writes keeps a baseline of its stored values.
    let mut profile = Profile::find_or_fail(created.id).await?;
    assert_eq!(profile.is_dirty()?, Some(false));
    profile.display_name = "Ada Lovelace".into();
    println!("changed: {:?}", profile.changed_fields()?);
    assert_eq!(profile.changed_fields()?, Some(vec!["display_name"]));
    assert_eq!(profile.is_field_dirty(Profile::columns.email)?, Some(false));
    // The inner `Option` is the column's value, `None` for NULL.
    assert_eq!(
        profile.original_value("display_name")?,
        Some(Some(DbValue::from("Ada")))
    );

    section("Updates write only what changed");
    // This UPDATE sets `display_name` and `updated_at` alone; see "Per task" below
    // for why that matters when two requests edit one row.
    let saved = profile.update().await?;
    assert_eq!(saved.display_name, "Ada Lovelace");
    assert_eq!(saved.is_dirty()?, Some(false));

    // A model with no change sends no UPDATE and keeps its `updated_at`.
    let unchanged = saved.clone().update().await?;
    assert_eq!(unchanged.updated_at, saved.updated_at);

    section("No baseline");
    // A model built by hand or deserialized from a request has no baseline of
    // its own (`None`: unknown, not unchanged), and its update writes every column.
    let from_request: Profile = serde_json::from_value(json!({
        "id": 999, "display_name": "Ghost", "email": "ghost@example.com", "logins": 0,
        "updated_at": "2026-01-01T00:00:00Z"
    }))?;
    assert_eq!(from_request.changed_fields()?, None);
    // So the usual gate saves unless the model is known to be unchanged.
    if from_request.is_dirty()? != Some(false) {
        println!("no baseline: an update would write every column");
    }

    // `forget_baseline` drops this task's baseline: the next update writes the row as held.
    let mut profile = Profile::find_or_fail(created.id).await?;
    profile.forget_baseline();
    assert_eq!(profile.is_dirty()?, None);
    profile.logins += 1;
    let profile = profile.update().await?;
    assert_eq!(profile.logins, 1);

    section("Per task");
    // Baselines are kept per async task (a request a server handles, a job): each
    // compares with the copy it read, so two tasks editing different columns of
    // one row both keep their change, instead of the last writer's stale copy
    // overwriting the other's.
    let id = profile.id;
    let handles: Vec<_> = ["first", "second"]
        .into_iter()
        .map(|who| {
            tokio::spawn(async move {
                let mut mine = Profile::find_or_fail(id).await?;
                if who == "first" {
                    mine.display_name = "Countess of Lovelace".into();
                } else {
                    mine.logins += 10;
                }
                mine.update().await
            })
        })
        .collect();
    for handle in handles {
        handle.await.expect("the task ran")?;
    }
    // Each task wrote only its own column, so neither change was lost.
    let merged = Profile::find_or_fail(id).await?;
    println!("{} with {} logins", merged.display_name, merged.logins);
    assert_eq!(
        (merged.display_name.as_str(), merged.logins),
        ("Countess of Lovelace", 11)
    );

    println!("\ndirty_tracking: done");
    Ok(())
}
