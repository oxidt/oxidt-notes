//! A database read (`oxidt_notes_postgres::read`) with the demo's page addresses.

use oxidt_notes_core::Id;
use oxidt_notes_postgres::read;
pub use oxidt_notes_postgres::read::{FIRST_CHOICES, Read};
use sqlx::PgPool;

use crate::store::Result;

fn page_href(page: Id) -> String {
    format!("/p/{page}")
}

pub async fn read(pool: &PgPool, database: Id) -> Result<Read> {
    read::read(pool, database, page_href).await
}

/// [`read`], with the pickers of the property `find` showing what matches its text.
pub async fn read_finding(pool: &PgPool, database: Id, find: Option<(Id, &str)>) -> Result<Read> {
    read::read_finding(pool, database, find, page_href).await
}
