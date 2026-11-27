//! Column types: dates and times, UUIDs, decimals, JSON, bytes, enums and newtypes.
//!
//! ```sh
//! cargo run --example column_types
//! ```

use tideorm::chrono::{Duration, NaiveDate, NaiveTime};
use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

// An enum stored as text: each variant names the value it stores.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    tideorm::orm::EnumIter,
    tideorm::orm::DeriveActiveEnum,
    serde::Serialize,
    serde::Deserialize,
)]
#[orm(rs_type = "String", db_type = "String(StringLen::None)")]
pub enum Status {
    #[default]
    #[orm(string_value = "pending")]
    Pending,
    #[orm(string_value = "paid")]
    Paid,
    #[orm(string_value = "refunded")]
    Refunded,
}

// A newtype takes its inner type's column (here BIGINT).
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    tideorm::orm::DeriveValueType,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Cents(pub i64);

#[tideorm::model(table = "payments")]
pub struct Payment {
    #[tideorm(primary_key)]
    pub id: Uuid, // a client-set key: UUID, BINARY(16) on MySQL, TEXT on SQLite
    pub status: Status,
    pub amount: Cents,
    pub fee_rate: Decimal, // exact on PostgreSQL and MySQL; a REAL on SQLite
    pub paid_at: Option<DateTime<Utc>>, // a moment: TIMESTAMPTZ on PostgreSQL
    pub due_on: NaiveDate,
    pub cutoff: NaiveTime,
    pub details: JsonValue, // JSONB, JSON, or TEXT on SQLite
    pub receipt: Option<Vec<u8>>,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<Payment>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;

    let due_on = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let base = Payment {
        status: Status::Pending,
        fee_rate: Decimal::new(29, 3), // 0.029
        due_on,
        cutoff: NaiveTime::from_hms_opt(17, 30, 0).unwrap(),
        ..Default::default()
    };
    let payments = [
        (
            Cents(4_999),
            json!({ "card": { "brand": "visa", "last4": "4242" }, "tags": ["web"] }),
        ),
        (
            Cents(12_000),
            json!({ "card": { "brand": "amex", "last4": "0005" }, "tags": ["web", "repeat"] }),
        ),
        (
            Cents(800),
            json!({ "transfer": { "iban": "DE89..." }, "tags": [] }),
        ),
    ];
    let mut ids = Vec::new();
    for (amount, details) in payments {
        let payment = Payment {
            id: Uuid::new_v4(),
            amount,
            details,
            ..base.clone()
        };
        ids.push(Payment::create(payment).await?.id);
    }

    section("Round trips");
    let mut first = Payment::find_or_fail(ids[0]).await?;
    assert_eq!(
        (first.amount, first.fee_rate, first.due_on),
        (Cents(4_999), Decimal::new(29, 3), due_on)
    );
    first.status = Status::Paid;
    first.paid_at = Some(Utc::now());
    first.receipt = Some(b"%PDF-1.7 ...".to_vec());
    let first = first.update().await?;
    println!(
        "{} {:?} {:?} at {:?}",
        first.id, first.status, first.amount, first.paid_at
    );

    section("Filters keep their types");
    // Enums, newtypes and dates compare as the column's own type.
    assert_eq!(
        Payment::query()
            .where_eq(Payment::STATUS, Status::Paid)
            .count()
            .await?,
        1
    );
    assert_eq!(
        Payment::query()
            .where_gte(Payment::AMOUNT, Cents(4_000))
            .count()
            .await?,
        2
    );
    let soon = due_on + Duration::days(7);
    assert_eq!(
        Payment::query()
            .where_between(Payment::DUE_ON, due_on, soon)
            .count()
            .await?,
        3
    );
    assert_eq!(
        Payment::query()
            .where_not_null(Payment::PAID_AT)
            .count()
            .await?,
        1
    );
    // The largest amount, read as the field's type.
    let largest: Option<Cents> = Payment::query().max(Payment::AMOUNT).await?;
    assert_eq!(largest, Some(Cents(12_000)));

    section("JSON");
    // These follow PostgreSQL's operators on every backend.
    let amex = Payment::query()
        .where_json_contains(Payment::DETAILS, json!({ "card": { "brand": "amex" } }));
    assert_eq!(amex.count().await?, 1);
    let cards = Payment::query().where_json_key_exists(Payment::DETAILS, "card");
    assert_eq!(cards.count().await?, 2);
    let repeat =
        Payment::query().where_json_contains(Payment::DETAILS, json!({ "tags": ["repeat"] }));
    assert_eq!(repeat.count().await?, 1);
    let found = Payment::query()
        .where_json_path_exists(Payment::DETAILS, "$.transfer.iban")
        .first_or_fail()
        .await?;
    println!("transfer: {}", found.details["transfer"]);

    println!("\ncolumn_types: done");
    Ok(())
}
