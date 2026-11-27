//! Raw SQL with bound values, and telling errors apart.
//!
//! ```sh
//! cargo run --example raw_sql_and_errors
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "accounts")]
#[unique_index("email")]
pub struct Account {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub email: String,
    pub country: String,
    pub active: bool,
}

// A row shape for raw reads: each field reads the column of its name.
#[derive(Debug, FromQueryResult)]
struct CountryTotal {
    country: String,
    accounts: i64,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Account>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    for (email, country) in [
        ("ada@example.com", "UK"),
        ("alan@example.com", "UK"),
        ("grace@example.com", "US"),
    ] {
        Account::create(Account {
            email: email.into(),
            country: country.into(),
            active: true,
            ..Default::default()
        })
        .await?;
    }

    section("Raw SQL");
    // Raw SQL is sent as written, so it uses the backend's own markers.
    // Never format a value into the text: bind it.
    let marker = if require_db()?.backend() == DatabaseType::Postgres {
        "$1"
    } else {
        "?"
    };

    let totals: Vec<CountryTotal> = Database::raw_as_with_params(
        &format!("SELECT country, COUNT(*) AS accounts FROM accounts GROUP BY country HAVING COUNT(*) >= {marker}"),
        [2.into()],
    )
    .await?;
    println!("{totals:?}");
    assert_eq!(totals.len(), 1);
    assert_eq!((totals[0].country.as_str(), totals[0].accounts), ("UK", 2));

    // Rows decoded into a model, and JSON rows for anything else.
    let uk: Vec<Account> = Database::raw_with_params(
        &format!("SELECT * FROM accounts WHERE country = {marker}"),
        ["UK".into()],
    )
    .await?;
    assert_eq!(uk.len(), 2);
    let rows = Database::raw_json("SELECT email, active FROM accounts ORDER BY id").await?;
    println!("{}", rows[0]);

    let changed = Database::execute_with_params(
        &format!("UPDATE accounts SET active = false WHERE country = {marker}"),
        ["US".into()],
    )
    .await?;
    assert_eq!(changed, 1);

    // A raw fragment inside a query takes `?` on every backend.
    let active = Account::query()
        .where_raw_with("LOWER(email) LIKE ?", ["a%".into()])
        .where_eq(Account::ACTIVE, true);
    assert_eq!(active.count().await?, 2);

    section("Errors");
    let duplicate = Account {
        email: "ada@example.com".into(),
        country: "FR".into(),
        ..Default::default()
    };
    match Account::create(duplicate).await {
        Ok(_) => unreachable!("the email is taken"),
        // The database's report, classified the same way on every backend.
        Err(e) if e.is_unique_violation() => {
            println!(
                "unique violation: {:?} sqlstate {:?}",
                e.failure_kind(),
                e.sqlstate()
            );
            println!("as an API answer: {} {}", e.http_status(), e.code());
            assert!(!e.is_retryable());
        }
        Err(e) => return Err(e),
    }

    // A record that must exist.
    let missing = Account::find_or_fail(9_999).await.unwrap_err();
    println!("{missing}");
    assert!(matches!(missing, Error::NotFound { .. }));
    assert_eq!(missing.http_status(), 404);

    // A query the builder refuses is reported before anything runs.
    let unsafe_order = Account::query().order_by("email; DROP TABLE accounts", Order::Asc);
    let refused = unsafe_order.validate().unwrap_err();
    println!("refused: {refused}");

    // Server errors carry the driver's error as their source and a context to log.
    let error = Database::raw_json("SELECT no_such_column FROM accounts")
        .await
        .unwrap_err();
    println!("{:?}: {error}", error.failure_kind());
    assert_eq!(error.failure_kind(), DbFailureKind::UndefinedColumn);

    println!("\nraw_sql_and_errors: done");
    Ok(())
}
