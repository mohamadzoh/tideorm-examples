//! Full-text search: an index per backend, search modes, ranking and highlighting.
//!
//! ```sh
//! cargo run --example fulltext
//! ```

use tideorm::fulltext::{FullTextIndex, HighlightConfig, SearchMode};
use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "guides")]
pub struct Guide {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub title: String,
    pub body: String,
}

const GUIDES: [(&str, &str); 5] = [
    (
        "Ownership in Rust",
        "The borrow checker enforces ownership and borrowing rules at compile time.",
    ),
    (
        "Async Rust",
        "Futures, executors and the async await syntax for concurrent programs.",
    ),
    (
        "Programming with traits",
        "Traits describe shared behaviour; generics programming builds on them.",
    ),
    (
        "JavaScript promises",
        "Promises and async functions in JavaScript, compared with callbacks.",
    ),
    (
        "Error handling",
        "Result and the question mark operator pass errors to the caller.",
    ),
];

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Guide>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    let db = require_db()?;
    let guides = GUIDES.map(|(title, body)| Guide {
        title: title.into(),
        body: body.into(),
        ..Default::default()
    });
    Guide::insert_all(guides.to_vec()).await?;

    section("The index");
    // PostgreSQL: a GIN index over to_tsvector; MySQL and MariaDB: a FULLTEXT index;
    // SQLite: an FTS5 table kept in step by triggers. In an app, run these in a migration.
    let index = FullTextIndex::new("idx_guides_search", "guides", ["title", "body"]);
    for statement in index.to_sql(db.backend()) {
        if statement.starts_with("CREATE") {
            println!("  {}", statement.chars().take(100).collect::<String>());
        }
        db.exec_raw(&statement).await?;
    }

    section("Search modes");
    let titles = |found: Vec<Guide>| found.into_iter().map(|g| g.title).collect::<Vec<_>>();

    // Natural language (the default).
    let found = Guide::search((Guide::TITLE, Guide::BODY), "ownership")
        .get()
        .await?;
    assert_eq!(titles(found), ["Ownership in Rust"]);

    // Boolean: `-term` leaves rows out; operators a user types are never read as SQL.
    let found = Guide::search((Guide::TITLE, Guide::BODY), "async -javascript")
        .mode(SearchMode::Boolean)
        .get()
        .await?;
    println!("async, not javascript: {:?}", titles(found.clone()));
    assert_eq!(titles(found), ["Async Rust"]);

    // The words in order, and words starting with a prefix (for autocomplete).
    // MySQL and MariaDB search only a column list that has a FULLTEXT index of its own.
    assert_eq!(
        Guide::search((Guide::TITLE, Guide::BODY), "borrow checker")
            .mode(SearchMode::Phrase)
            .count()
            .await?,
        1
    );
    let found = Guide::search((Guide::TITLE, Guide::BODY), "trai")
        .mode(SearchMode::Prefix)
        .get()
        .await?;
    assert_eq!(titles(found), ["Programming with traits"]);

    section("Ranking and highlighting");
    let ranked = Guide::search((Guide::TITLE, Guide::BODY), "async")
        .highlight(HighlightConfig::default().whole_text())
        .limit(5)
        .get_ranked()
        .await?;
    // Higher is better on every backend; compare ranks within one backend only.
    for result in &ranked {
        println!("{:.3}  {}", result.rank, result.record.title);
        for field in result.highlights.iter().filter(|f| f.match_count > 0) {
            println!("        {}: {}", field.field, field.highlighted);
        }
    }
    assert_eq!(ranked.len(), 2);
    assert!(ranked[0].rank >= ranked[1].rank);

    // Highlighting escapes HTML around the tags, so stored markup reaches a page as text.
    let marked = HighlightConfig::default()
        .whole_text()
        .highlight("a <b>fast</b> async runtime", "async");
    assert_eq!(
        marked,
        "a &lt;b&gt;fast&lt;/b&gt; <mark>async</mark> runtime"
    );

    println!("\nfulltext: done");
    Ok(())
}
