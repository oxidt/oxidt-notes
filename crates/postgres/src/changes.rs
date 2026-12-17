//! What changed in a space, in commit order, with who did it: for an agent that works beside
//! others and for a page of recent changes. The database writes it (migration 10).

use oxidt_notes_core::Id;
use sqlx::{PgPool, Row};

use crate::store::Result;

/// How many changes are kept; the trigger drops older ones.
pub const KEPT: i64 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub seq: i64,
    pub node: Id,
    /// "page", "database", "row", "property" or "view".
    pub kind: String,
    /// The database of a row, property or view.
    pub database: Option<Id>,
    /// "created", "changed", "trashed", "restored" or "deleted". Several saves by one actor
    /// within five minutes are one line, at the place of the last.
    pub action: String,
    /// Its title then; empty once it is deleted for good.
    pub title: String,
    pub actor: String,
    pub at: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Changes {
    /// Oldest first.
    pub items: Vec<Change>,
    /// Ask with this next time.
    pub cursor: i64,
    /// There are more after `cursor` already.
    pub more: bool,
    /// Changes after the cursor asked with are no longer kept: read again what you rely on.
    pub missed: bool,
}

/// The changes after `cursor`, at most `limit`; without a cursor the latest ones, to start.
pub async fn since(pool: &PgPool, cursor: Option<i64>, limit: i64) -> Result<Changes> {
    let limit = limit.clamp(1, 500);
    let rows = sqlx::query(
        "SELECT * FROM (SELECT seq, node_id, kind, database_id, action, title, actor, at, \
            max(seq) OVER () AS newest FROM changes WHERE seq > COALESCE($1, 0) \
            ORDER BY CASE WHEN $1 IS NULL THEN -seq ELSE seq END LIMIT $2) c ORDER BY seq",
    )
    .bind(cursor)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let newest: i64 = rows.first().map_or(0, |row| row.get("newest"));
    let items: Vec<Change> = rows
        .iter()
        .map(|row| Change {
            seq: row.get("seq"),
            node: row.get("node_id"),
            kind: row.get("kind"),
            database: row.get("database_id"),
            action: row.get("action"),
            title: row.get("title"),
            actor: row.get("actor"),
            at: row.get("at"),
        })
        .collect();
    let last = items.last().map_or(cursor.unwrap_or(0), |item| item.seq);
    Ok(Changes {
        more: newest > last,
        missed: cursor.is_some_and(|cursor| cursor < newest - KEPT),
        cursor: last,
        items,
    })
}
