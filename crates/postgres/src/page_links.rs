//! What `[[links]]` and page references can point at: everything outside the trash
//! (`oxidt_notes_core::page_links`).

use oxidt_notes_core::{
    Id,
    page_links::{LinkKind, Linkable, targets},
};
use sqlx::{PgPool, Row};

use crate::store;

/// Every page, database and row outside the trash, as link targets.
pub async fn linkables(pool: &PgPool) -> store::Result<Vec<Linkable>> {
    let rows = sqlx::query(
        "SELECT id, 'page' AS kind, title, parent_id, created_at FROM pages \
         WHERE deleted_at IS NULL \
         UNION ALL \
         SELECT id, 'database', name, parent_id, created_at FROM databases \
         WHERE deleted_at IS NULL \
         UNION ALL \
         SELECT id, 'row', title, database_id, created_at FROM active_rows",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| Linkable {
            id: row.get("id"),
            kind: match row.get::<&str, _>("kind") {
                "page" => LinkKind::Page,
                "database" => LinkKind::Database,
                _ => LinkKind::Row,
            },
            title: row.get("title"),
            parent: row.get("parent_id"),
            created_at: row.get("created_at"),
        })
        .collect())
}

/// The pages with these ids that are not in the trash, as `(id, title)`.
pub async fn pages_by_ids(pool: &PgPool, ids: &[Id]) -> store::Result<Vec<(Id, String)>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query("SELECT id, title FROM pages WHERE deleted_at IS NULL AND id = ANY($1)")
        .bind(ids)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("id"), row.get("title")))
        .collect())
}

/// A first page of the pages whose title contains `query` (those starting with it first): a
/// page reference's picker.
pub async fn page_choices(
    pool: &PgPool,
    query: &str,
    limit: i64,
) -> store::Result<Vec<(Id, String)>> {
    let escaped = query
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let rows = sqlx::query(
        "SELECT id, title FROM pages WHERE deleted_at IS NULL AND title ILIKE $1 \
         ORDER BY (title ILIKE $2) DESC, lower(title), id LIMIT $3",
    )
    .bind(format!("%{escaped}%"))
    .bind(format!("{escaped}%"))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("id"), row.get("title")))
        .collect())
}

/// The pages and rows whose body links to `id`, oldest first. Bodies are scanned on each read;
/// nothing is stored, so a rename, a trash or a restore shows at once.
pub async fn linked_from(pool: &PgPool, all: &[Linkable], id: Id) -> store::Result<Vec<Linkable>> {
    let rows = sqlx::query(
        "SELECT id, body FROM pages WHERE deleted_at IS NULL AND body LIKE '%[[%' \
         UNION ALL SELECT id, body FROM active_rows WHERE body LIKE '%[[%'",
    )
    .fetch_all(pool)
    .await?;
    let mut from: Vec<Linkable> = rows
        .iter()
        .filter(|row| row.get::<Id, _>("id") != id)
        .filter(|row| targets(row.get("body"), Some(row.get("id")), all).contains(&id))
        .filter_map(|row| {
            all.iter()
                .find(|item| item.id == row.get::<Id, _>("id"))
                .cloned()
        })
        .collect();
    from.sort_by_key(|item| (item.created_at, item.id));
    Ok(from)
}
