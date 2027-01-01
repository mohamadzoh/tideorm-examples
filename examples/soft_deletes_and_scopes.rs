//! Soft deletes (rows marked, not removed) and reusable query scopes.
//!
//! ```sh
//! cargo run --example soft_deletes_and_scopes
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

// `soft_delete` makes every delete set `deleted_at`, and every read leave those rows out.
#[tideorm::model(table = "documents", soft_delete)]
pub struct Document {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub title: String,
    pub status: String,
    pub pinned: bool,
    pub deleted_at: Option<Timestamp>,
}

// Scopes are named filters: `Document::query().published().pinned()`.
#[tideorm::scopes]
impl Document {
    pub fn published(query: QueryBuilder<Self>) -> QueryBuilder<Self> {
        query.where_eq(Document::STATUS, "published")
    }

    pub fn pinned(query: QueryBuilder<Self>) -> QueryBuilder<Self> {
        query.where_eq(Document::PINNED, true)
    }

    pub fn titled(query: QueryBuilder<Self>, text: &str) -> QueryBuilder<Self> {
        query.where_contains(Document::TITLE, text)
    }
}

// A plain function over a query composes too, and can be generic over the model.
fn newest_first<M: Model>(query: QueryBuilder<M>) -> QueryBuilder<M> {
    query.order_desc(M::primary_key_name())
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Document>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    let docs = Document::insert_all(
        [
            ("Roadmap", "published", true),
            ("Release notes", "published", false),
            ("Draft notes", "draft", false),
            ("Old roadmap", "published", true),
        ]
        .map(|(title, status, pinned)| Document {
            title: title.into(),
            status: status.into(),
            pinned,
            ..Default::default()
        })
        .to_vec(),
    )
    .await?;

    section("Scopes");
    let pinned = Document::query().published().pinned().count().await?;
    assert_eq!(pinned, 2);
    let titles = newest_first(Document::query().titled("notes"))
        .pluck(Document::TITLE)
        .await?;
    println!("titles with 'notes', newest first: {titles:?}");
    assert_eq!(titles, ["Draft notes", "Release notes"]);

    section("Soft delete");
    let old = docs[3].clone();
    let old_id = old.id;
    // Marks the row and returns it as stored.
    let old = old.soft_delete().await?;
    assert!(old.is_deleted());
    // Every read leaves it out, `find` included.
    assert!(Document::find(old_id).await?.is_none());
    assert_eq!(Document::query().published().pinned().count().await?, 1);

    // Reach the trash on purpose.
    assert_eq!(Document::query().with_trashed().count().await?, 4);
    let trashed = Document::query()
        .only_trashed()
        .pluck(Document::TITLE)
        .await?;
    assert_eq!(trashed, ["Old roadmap"]);

    // A query delete marks too; it needs a filter, like any bulk write.
    Document::query()
        .where_eq(Document::STATUS, "draft")
        .delete()
        .await?;
    assert_eq!(Document::count().await?, 2);

    section("Restore and purge");
    let restored = old.restore().await?;
    assert!(!restored.is_deleted());
    assert!(Document::find(old_id).await?.is_some());

    // Remove the trash for good: only rows trashed before the cutoff.
    let cutoff = Timestamp::now() + tideorm::jiff::SignedDuration::from_secs(1);
    let purged = Document::query()
        .only_trashed()
        .where_lt(Document::DELETED_AT, cutoff)
        .force_delete()
        .await?;
    println!("purged {purged} trashed document(s)");
    assert_eq!(purged, 1); // the draft
    assert_eq!(Document::query().with_trashed().count().await?, 3);

    // `force_delete` on a model removes it outright.
    assert_eq!(restored.force_delete().await?, 1);
    assert_eq!(Document::query().with_trashed().count().await?, 2);

    println!("\nsoft_deletes_and_scopes: done");
    Ok(())
}
