//! Transactions: commit and rollback, savepoints, row locks and retries.
//!
//! ```sh
//! cargo run --example transactions
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

#[tideorm::model(table = "bank_accounts")]
pub struct Account {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub owner: String,
    pub balance: i64,
}

#[tideorm::model(table = "ledger_entries")]
pub struct LedgerEntry {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub account_id: i64,
    pub amount: i64,
    pub note: String,
}

/// Move money between two accounts. It opens no transaction of its own: model
/// calls inside a caller's transaction join it, with no handle passed around.
async fn transfer(from: i64, to: i64, amount: i64) -> tideorm::Result<()> {
    // `lock_for_update` keeps another transaction from changing the rows until
    // this one ends (SQLite locks the whole database at the first write instead).
    let mut source = Account::query()
        .where_eq(Account::ID, from)
        .lock_for_update()
        .first_or_fail()
        .await?;
    let mut target = Account::query()
        .where_eq(Account::ID, to)
        .lock_for_update()
        .first_or_fail()
        .await?;

    for (account_id, amount) in [(from, -amount), (to, amount)] {
        LedgerEntry::create(LedgerEntry {
            account_id,
            amount,
            note: "transfer".into(),
            ..Default::default()
        })
        .await?;
    }
    if source.balance < amount {
        // An `Err` rolls back everything above, the ledger rows included.
        return Err(Error::validation("amount", "insufficient funds"));
    }
    source.balance -= amount;
    target.balance += amount;
    source.update().await?;
    target.update().await?;
    Ok(())
}

async fn balances() -> tideorm::Result<Vec<i64>> {
    Account::query()
        .order_asc(Account::ID)
        .pluck(Account::BALANCE)
        .await
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    TideConfig::init()
        .database(database_url())
        .models::<(Account, LedgerEntry)>()
        .sync(true)
        .force_sync(true)
        .connect()
        .await?;
    let db = require_db()?;

    let alice = Account::create(Account {
        owner: "Alice".into(),
        balance: 100,
        ..Default::default()
    })
    .await?;
    let bob = Account::create(Account {
        owner: "Bob".into(),
        balance: 50,
        ..Default::default()
    })
    .await?;

    section("Commit");
    // `Ok` commits.
    db.transaction(async |_tx| transfer(alice.id, bob.id, 30).await)
        .await?;
    println!("after a transfer of 30: {:?}", balances().await?);
    assert_eq!(balances().await?, [70, 80]);

    section("Rollback");
    let refused = db
        .transaction(async |_tx| transfer(alice.id, bob.id, 500).await)
        .await;
    println!("a transfer of 500: {}", refused.unwrap_err());
    assert_eq!(balances().await?, [70, 80]);
    assert_eq!(LedgerEntry::count().await?, 2); // only the committed transfer's entries

    // `atomically` is the same for a future that needs no handle.
    db.atomically(transfer(bob.id, alice.id, 10)).await?;
    assert_eq!(balances().await?, [80, 70]);

    section("Savepoints");
    // A transaction inside another is a savepoint: its failure undoes only its own
    // work, and the outer transaction can carry on.
    db.transaction(async |_tx| {
        LedgerEntry::create(LedgerEntry {
            account_id: alice.id,
            amount: 0,
            note: "audit".into(),
            ..Default::default()
        })
        .await?;
        let optional = Database::current()?
            .transaction(async |_tx| transfer(alice.id, bob.id, 1_000).await)
            .await;
        println!("optional transfer skipped: {}", optional.is_err());
        Ok(())
    })
    .await?;
    let notes = LedgerEntry::query()
        .where_eq(LedgerEntry::NOTE, "audit")
        .count()
        .await?;
    assert_eq!((notes, LedgerEntry::count().await?), (1, 5));

    section("Retrying");
    // A deadlock or serialization failure rolls the whole transaction back; this
    // runs it again, up to 3 runs in all. The closure may run more than once, so
    // keep emails and other side effects outside it.
    db.transaction_retrying(TransactionOptions::default(), 3, async |_tx| {
        transfer(alice.id, bob.id, 5).await
    })
    .await?;
    assert_eq!(balances().await?, [75, 75]);

    section("A counter without a lock");
    // One conditional statement needs no lock: 0 rows means the balance ran out.
    let charge = |amount: i64| async move {
        Account::update_all()
            .decrement(Account::BALANCE, amount)
            .where_eq(Account::ID, alice.id)
            .where_gte(Account::BALANCE, amount)
            .execute()
            .await
    };
    assert_eq!(charge(70).await?, 1);
    assert_eq!(charge(70).await?, 0);
    assert_eq!(balances().await?, [5, 75]);

    println!("\ntransactions: done");
    Ok(())
}
