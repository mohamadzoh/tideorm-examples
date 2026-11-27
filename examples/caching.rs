//! The query cache: cached reads, automatic invalidation, manual entries and statistics.
//!
//! ```sh
//! cargo run --example caching
//! ```

use std::time::Duration;
use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "cached_articles")]
pub struct Article {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub title: String,
    pub published: bool,
}

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Totals {
    articles: u64,
    published: u64,
}

async fn published() -> tideorm::Result<Vec<Article>> {
    Article::query()
        .where_eq(Article::PUBLISHED, true)
        .order_asc(Article::ID)
        .cache(Duration::from_secs(60))
        .get()
        .await
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    // The cache starts disabled; turn it on once at startup.
    QueryCache::init_global(CacheConfig::default().enabled(true).max_entries(500));
    TideConfig::init()
        .database(database_url())
        .models::<Article>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    let cache = QueryCache::global();

    for (title, published) in [("Caching", true), ("Indexes", true), ("Draft", false)] {
        Article::create(Article {
            title: title.into(),
            published,
            ..Default::default()
        })
        .await?;
    }

    section("Cached reads");
    cache.reset_stats();
    assert_eq!(published().await?.len(), 2); // a miss: reads the database and stores
    assert_eq!(published().await?.len(), 2); // a hit: no query
    let stats = cache.stats();
    println!("{} hit(s), {} miss(es)", stats.hits, stats.misses);
    assert_eq!((stats.hits, stats.misses), (1, 1));

    section("Invalidation");
    // Every write TideORM makes drops the cached reads of the database it wrote to,
    // so the next read sees it.
    let mut draft = Article::query()
        .where_eq(Article::TITLE, "Draft")
        .first_or_fail()
        .await?;
    draft.published = true;
    draft.update().await?;
    assert_eq!(published().await?.len(), 3);

    // Reads inside a transaction skip the cache, so they see the transaction's writes.
    require_db()?
        .transaction(async |_tx| {
            Article::update_all()
                .set(Article::PUBLISHED, false)
                .where_eq(Article::TITLE, "Indexes")
                .execute()
                .await?;
            assert_eq!(published().await?.len(), 2);
            Ok(())
        })
        .await?;
    assert_eq!(published().await?.len(), 2);

    section("Keys of your own");
    // Rows that depend on something the SQL does not show, such as a session's
    // role, get a key per value, so reads under different values never share an entry.
    let as_role = |role: &'static str| {
        Article::query()
            .order_asc(Article::TITLE)
            .cache_with_key(role, Duration::from_secs(30))
            .get()
    };
    cache.reset_stats();
    as_role("role:admin").await?;
    as_role("role:admin").await?;
    as_role("role:viewer").await?;
    let stats = cache.stats();
    assert_eq!((stats.hits, stats.misses), (1, 2));

    // Entries for anything else, tagged with the tables they depend on.
    let totals = Totals {
        articles: Article::count().await?,
        published: 2,
    };
    cache.set_tagged(
        "stats:totals",
        &totals,
        Some(Duration::from_secs(300)),
        ["cached_articles"],
    )?;
    assert_eq!(cache.get::<Totals>("stats:totals"), Some(totals));

    // A write drops the tagged entry too.
    Article::create(Article {
        title: "New".into(),
        ..Default::default()
    })
    .await?;
    assert_eq!(cache.get::<Totals>("stats:totals"), None);

    cache.invalidate_model("cached_articles"); // every entry reading the table
    cache.clear(); // everything
    assert!(cache.is_empty());

    println!("\ncaching: done");
    Ok(())
}
