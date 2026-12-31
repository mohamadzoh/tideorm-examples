# TideORM Examples

Runnable examples of the main [TideORM](https://github.com/mohamadzoh/tideorm) features. Each one is a short program that sets up its own tables, shows one area of the API, and checks its own results with `assert!`, so a run that ends with `<name>: done` did what it says.

[![Website](https://img.shields.io/badge/website-tideorm.com-blue.svg)](https://tideorm.com)
[![Rust](https://img.shields.io/badge/rust-1.94+-orange.svg)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Coding agents should read [AGENTS.md](AGENTS.md) first.

## Running them

```bash
cargo run --example crud
```

No setup is needed: every example runs on a fresh SQLite file in the system's temporary directory. To run one on a server, set `EXAMPLES_DATABASE_URL` in the environment or in a `.env` file (see [.env.example](.env.example)):

```bash
EXAMPLES_DATABASE_URL=postgres://postgres:postgres@localhost:5432/tideorm_examples cargo run --example crud
EXAMPLES_DATABASE_URL=mysql://root@localhost:3306/tideorm_examples cargo run --example crud   # MySQL or MariaDB
```

> **Use a throwaway database.** The examples drop and recreate their tables on every run. Point `EXAMPLES_DATABASE_URL` at a database created for them, never at one holding data you want to keep.

The same programs run on PostgreSQL, MySQL, MariaDB and SQLite: TideORM picks the dialect from the URL. `arrays` uses native array columns on PostgreSQL and JSON arrays elsewhere.

To run them all and stop at the first failure:

```bash
bash run-all-examples.sh     # or, on Windows: .\run-all-examples.ps1
```

## The examples

Start with the first four; the rest can be read in any order.

| Example | Shows |
|---|---|
| [`crud`](examples/crud.rs) | Defining a model, creating, finding, updating, deleting |
| [`queries`](examples/queries.rs) | Typed filters, OR groups, request-driven filters, ordering, paging, aggregates, `pluck` |
| [`relations`](examples/relations.rs) | `HasOne`, `HasMany`, `BelongsTo`: nested saves, lazy and eager loading, filtering by related rows |
| [`transactions`](examples/transactions.rs) | Transactions that calls join on their own, rollbacks, savepoints, retries |
| [`axum_api`](examples/axum_api.rs) | A JSON API with [Axum](https://github.com/tokio-rs/axum): handlers with no database argument, errors as HTTP statuses; `-- serve` serves it |
| [`relations_advanced`](examples/relations_advanced.rs) | Many-to-many through a pivot, polymorphic relations, self-referencing trees |
| [`batch_writes`](examples/batch_writes.rs) | `insert_all`, upserts, bulk updates and deletes, the guards on unfiltered writes |
| [`validation_and_callbacks`](examples/validation_and_callbacks.rs) | `#[validate]` rules, custom validation, lifecycle callbacks |
| [`dirty_tracking`](examples/dirty_tracking.rs) | Changed fields, original values, `update()` writing only what changed |
| [`soft_deletes_and_scopes`](examples/soft_deletes_and_scopes.rs) | Soft deletes, the trash, restoring, reusable query scopes |
| [`column_types`](examples/column_types.rs) | Dates and times, UUID keys, decimals, JSON, bytes, enums, newtypes |
| [`arrays`](examples/arrays.rs) | Array filters and in-place array updates: native arrays on PostgreSQL, JSON arrays elsewhere |
| [`advanced_queries`](examples/advanced_queries.rs) | Joins, `GROUP BY`/`HAVING`, subqueries, unions, window functions, CTEs |
| [`raw_sql_and_errors`](examples/raw_sql_and_errors.rs) | Raw SQL with bound values, typed raw rows, telling errors apart |
| [`migrations`](examples/migrations.rs) | Writing migrations, running, previewing and rolling them back |
| [`seeding`](examples/seeding.rs) | Seeders with dependencies, re-runs, rollbacks |
| [`schema_sync`](examples/schema_sync/main.rs) | Finding models by path, syncing tables, reading the catalog, exporting the schema |
| [`multiple_databases`](examples/multiple_databases.rs) | Several databases at once, scoped blocks, pinned sessions, pool status |
| [`caching`](examples/caching.rs) | The query cache and what invalidates it |
| [`entity_manager`](examples/entity_manager.rs) | The identity map, saving an aggregate, the unit of work |
| [`encryption_and_tokens`](examples/encryption_and_tokens.rs) | Encrypted fields, password hashes, hidden fields, record tokens |
| [`attachments_and_translations`](examples/attachments_and_translations.rs) | File attachments with metadata, translated fields and fallbacks |
| [`fulltext`](examples/fulltext.rs) | Full-text indexes, search modes, ranking and highlighting |
| [`logging_and_profiling`](examples/logging_and_profiling.rs) | SQL previews, the query log, the profiler, the query analyzer |

## Versions

The examples use the TideORM release that [`Cargo.toml`](Cargo.toml) names, from crates.io, with every backend and feature module turned on, so any example runs with a plain `cargo run`. An application turns on only what it uses; see [Installation](https://tideorm.com/installation.html).

To try them against a local TideORM checkout, add `path = "../tideorm"` to the `tideorm` line as a local edit (keep it out of commits). The checkout's version must satisfy the one the line names.

## Adding an example

1. Add `examples/<name>.rs` (or `examples/<name>/main.rs` for one with modules of its own); Cargo finds it by itself.
2. Connect with `database_url()` from this crate and `.sync(true).force_sync(true)`, give its tables names no other example uses, and check what it shows with `assert!`.
3. End it with `println!("\n<name>: done")`, and add a row to the table above.
4. Run it on SQLite and at least one server, and run `cargo clippy --examples -- -D warnings`.

## Links

- [Guide](https://tideorm.com) and [API reference](https://docs.rs/tideorm)
- [TideORM](https://github.com/mohamadzoh/tideorm) and its [CLI](https://github.com/mohamadzoh/tideorm-cli)
- [Issues](https://github.com/mohamadzoh/tideorm-examples/issues)

## License

MIT; see [LICENSE](LICENSE).
