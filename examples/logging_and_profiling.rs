//! Seeing what runs: query previews, the query log, the profiler and the query analyzer.
//!
//! ```sh
//! cargo run --example logging_and_profiling
//! TIDE_LOG_QUERIES=1 cargo run --example crud   # print every statement of any program
//! ```

use std::sync::{Arc, Mutex};
use std::time::Duration;
use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "events")]
pub struct Event {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub kind: String,
    pub user_id: i64,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Event>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    let events = (1..=12).map(|i| Event {
        kind: if i % 3 == 0 { "signup" } else { "login" }.into(),
        user_id: i % 4,
        ..Default::default()
    });
    Event::insert_all(events.collect()).await?;

    section("Before a query runs");
    let query = Event::query()
        .where_eq(Event::KIND, "signup")
        .order_desc(Event::ID)
        .limit(5);
    // The SQL, its bound parameters, and the reason a query would be refused.
    println!("{}", query.debug());
    // Another backend's dialect, without connecting to it.
    println!("{}", query.build_sql_preview_for(DatabaseType::MySQL));
    query.validate()?;

    section("The query log");
    QueryLogger::global()
        .level(LogLevel::Debug) // print every statement; history and stats are kept at any level
        .slow_query_threshold(Duration::from_millis(50))
        .history_limit(50)
        .enable();
    // Printed lines go to stderr, or to a sink: hand them to your own logger.
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    QueryLogger::set_sink(move |_entry, text| sink.lock().unwrap().push(text.to_owned()));

    QueryLogger::clear_history();
    query.get().await?;
    Event::query().where_eq(Event::USER_ID, 1).count().await?;
    for entry in QueryLogger::history() {
        println!(
            "{:?} {:?} rows: {:?} in {:?}",
            entry.operation, entry.table, entry.rows, entry.duration
        );
    }
    assert_eq!(QueryLogger::history().len(), 2);
    println!("{}", QueryLogger::stats());
    QueryLogger::clear_sink();
    QueryLogger::global().disable();
    let printed = seen.lock().unwrap().clone();
    println!(
        "the sink got {} line(s), such as: {}",
        printed.len(),
        printed[0]
    );

    section("The profiler");
    // Counts every statement in the process while enabled.
    GlobalProfiler::enable();
    GlobalProfiler::reset();
    // An N+1 pattern: one query per user.
    for user_id in 0..4 {
        Event::query()
            .where_eq(Event::USER_ID, user_id)
            .get()
            .await?;
    }
    let stats = GlobalProfiler::stats();
    println!(
        "{} queries, average {:?}",
        stats.total_queries,
        stats.avg_query_time()
    );
    assert_eq!(stats.total_queries, 4);
    GlobalProfiler::disable();

    // A profiling session of your own, with hints such as a likely N+1.
    let mut profiler = Profiler::start();
    for user_id in 0..12 {
        profiler.record_full(
            ProfiledQuery::new(
                format!("SELECT * FROM events WHERE user_id = {user_id}"),
                Duration::from_millis(3),
            )
            .with_table("events"),
        );
    }
    let report = profiler.stop();
    for hint in report.suggestions() {
        println!("hint: {hint}");
    }
    assert!(!report.suggestions().is_empty());

    section("The query analyzer");
    // Reads the SQL text; it does not ask the database for a plan.
    for suggestion in QueryAnalyzer::analyze("SELECT * FROM events WHERE LOWER(kind) = 'login'") {
        println!("[{}] {}", suggestion.level.label(), suggestion.title);
    }

    println!("\nlogging_and_profiling: done");
    Ok(())
}
