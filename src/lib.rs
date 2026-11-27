//! Shared setup for the TideORM examples in `examples/`.
//!
//! Every example runs on a database of its own with no configuration: a fresh
//! SQLite file. To run one on a server instead, set `EXAMPLES_DATABASE_URL`
//! (in the environment or a `.env` file) to a database created for the
//! examples: they drop and recreate their tables on every run.

/// The variable naming the database the examples use instead of SQLite.
pub const URL_VARIABLE: &str = "EXAMPLES_DATABASE_URL";

/// The URL of the database the running example uses: `EXAMPLES_DATABASE_URL`
/// when it is set, else an empty SQLite file named after the example in the
/// system's temporary directory.
pub fn database_url() -> String {
    let _ = dotenvy::dotenv();
    if let Ok(url) = std::env::var(URL_VARIABLE) {
        return url;
    }
    let name = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "example".into());
    let path = std::env::temp_dir().join(format!("tideorm-example-{name}.db"));
    for suffix in [
        "",
        "-wal",
        "-shm",
        "-journal",
        ".tideorm-migrations.lock",
        ".tideorm-seeds.lock",
    ] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    format!("sqlite://{}?mode=rwc", path.display())
}

/// Print a section heading, so the output reads as the example does.
pub fn section(title: &str) {
    println!("\n== {title}");
}
