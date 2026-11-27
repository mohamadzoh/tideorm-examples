//! Encrypted columns, password hashes and opaque record tokens.
//!
//! ```sh
//! ENCRYPTION_KEY=$(openssl rand -hex 32) cargo run --example encryption_and_tokens
//! ```

use tideorm::prelude::*;
use tideorm_examples::{database_url, section};

// `encrypted` columns hold ciphertext; the field holds plaintext.
// `tokenize` gives each record a token that names it without showing its id.
#[tideorm::model(
    table = "patients",
    encrypted = "phone, notes",
    tokenize,
    hidden = "id, password_hash"
)]
pub struct Patient {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
    pub name: String,
    pub phone: String,
    pub notes: Option<Vec<String>>, // any serde type can be encrypted
    pub password_hash: String,
}

#[tideorm::model(table = "invoices", tokenize)]
pub struct Invoice {
    #[tideorm(primary_key, auto_increment)]
    pub id: i64,
}

#[tokio::main]
async fn main() -> tideorm::Result<()> {
    // Load the key from the environment or a secret manager, never from source.
    let key = std::env::var("ENCRYPTION_KEY").unwrap_or_else(|_| {
        println!("ENCRYPTION_KEY is not set; using a throwaway key for this run");
        // shortcut: not a secret, only unique per run; real apps must set ENCRYPTION_KEY.
        format!("{:?}{}", std::time::SystemTime::now(), std::process::id())
    });
    TideConfig::init()
        .database(database_url())
        .models::<(Patient, Invoice)>()
        .sync(true)
        .force_sync(true)
        .encryption_key(&key)
        .connect()
        .await?;

    section("Encrypted fields");
    let patient = Patient::create(Patient {
        name: "Ada".into(),
        phone: "+44 20 7946 0000".into(),
        notes: Some(vec!["allergic to penicillin".into()]),
        password_hash: Hashed::try_new("correct horse battery staple")?
            .hash()
            .to_owned(),
        ..Default::default()
    })
    .await?;

    let stored = require_db()?
        .query_raw_json("SELECT phone FROM patients")
        .await?;
    println!("stored:  {}", stored[0]["phone"]);
    assert_ne!(stored[0]["phone"], "+44 20 7946 0000");
    let loaded = Patient::find_or_fail(patient.id).await?;
    println!("as read: {}", loaded.phone);
    assert_eq!(loaded.phone, "+44 20 7946 0000");
    assert_eq!(
        loaded.notes.as_deref(),
        Some(&["allergic to penicillin".to_string()][..])
    );

    // Each write uses a fresh nonce, so the database cannot compare plaintext:
    // filters on an encrypted column are refused rather than silently match nothing.
    let refused = Patient::query()
        .where_eq(Patient::PHONE, "+44 20 7946 0000")
        .get()
        .await;
    assert!(refused.is_err());
    // NULL is stored as NULL, so these still work.
    assert_eq!(
        Patient::query()
            .where_not_null(Patient::NOTES)
            .count()
            .await?,
        1
    );

    section("Password hashes");
    // Argon2; `Hashed` never shows the hash in Debug, Display or Serialize.
    let hash = Hashed::from_hash(loaded.password_hash.clone());
    assert!(hash.verify("correct horse battery staple"));
    assert!(!hash.verify("Tr0ub4dor&3"));
    println!("{hash:?}");

    section("Tokens");
    let token = loaded.to_token()?;
    println!("token: {token}");
    assert_eq!(Patient::decode_token(&token)?, patient.id); // no query
    let found = Patient::find_by_token(&token)
        .await?
        .expect("the token names a patient");
    assert_eq!(found.name, "Ada");

    // A token from a request may be garbled, forged or minted for another table:
    // `find_by_token` and `try_decode_token` answer all of those with `None`.
    let invoice_token = Invoice::tokenize_id(patient.id)?;
    assert_eq!(
        Patient::find_by_token(&invoice_token).await?.map(|p| p.id),
        None
    );
    assert_eq!(Patient::try_decode_token("v2.not-a-token")?, None);

    // An API response: `hidden` drops the id and the hash, and the token stands in.
    let mut body = found.try_to_json(None)?;
    body["token"] = json!(found.to_token()?);
    println!("{body}");
    assert!(body.get("id").is_none() && body.get("password_hash").is_none());

    println!("\nencryption_and_tokens: done");
    Ok(())
}
