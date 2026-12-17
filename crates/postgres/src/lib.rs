//! Postgres storage for oxidt-notes: the pages and databases of one notes space, their rows,
//! links, version history and trash. `oxidt-notes-core` holds the rules; callers validate
//! with it first and this crate writes what it accepted.
//!
//! One space is one Postgres schema. [`open`] makes it and hands back a pool that sees only
//! that schema, so the tables never meet the app's own, and an id from another space is not
//! there. An app with several teams opens one per team; who may open which is the app's.
//!
//! Every write goes through [`store::write`]: one at a time per space, with its history in the
//! same transaction, as the [`actor`] set around it.

pub mod actor;
pub mod changes;
pub mod edits;
pub mod keys;
pub mod links;
pub mod page_links;
pub mod read;
pub mod store;

use std::str::FromStr;

use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

/// The tables' migrations, for an app that runs them on its own pool. [`open`] does it itself.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

/// Opens the notes space `schema` in the database at `url`, with at most `connections`
/// connections: makes the schema when it is new and brings its tables up to date.
///
/// `schema` is lowercase letters, digits and `_`, not starting with a digit. The connection
/// must keep its session settings, so it cannot go through a transaction-mode pooler.
pub async fn open(url: &str, schema: &str, connections: u32) -> Result<PgPool, sqlx::Error> {
    let fits = schema.len() <= 63
        && schema.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && schema
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !fits {
        return Err(sqlx::Error::Configuration(
            format!("\"{schema}\" is not a usable schema name").into(),
        ));
    }
    let options = PgConnectOptions::from_str(url)?.options([("search_path", schema)]);
    let pool = PgPoolOptions::new()
        .max_connections(connections)
        .connect_with(options)
        .await?;
    sqlx::query(&format!("CREATE SCHEMA IF NOT EXISTS {schema}"))
        .execute(&pool)
        .await?;
    MIGRATOR.run(&pool).await?;
    Ok(pool)
}
