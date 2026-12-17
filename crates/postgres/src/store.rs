//! Storage: plain SQL over seven tables. Nothing here knows the rules; callers validate with
//! oxidt-notes-core first and pass what it accepted.

use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    DatabaseRow, DatabaseView, Id, Property, PropertyKind, RelationConfig, RelationLimit,
    TimestampMillis, UnreadableProperty, ViewColumn, ViewConfig, ViewType,
    history::{KEPT_VERSIONS, RowSnapshot, VersionKind, folds, restore_plan, snapshot_of},
    tree::{Node, NodeKind, check_move, check_parent},
    value_tag,
};
use serde_json::Value;
use sqlx::{PgPool, Row};

use crate::keys::{Created, Key, claim};

pub type Result<T> = std::result::Result<T, sqlx::Error>;

pub struct Database {
    /// The stale-edit token: a rename, a new icon or a move adds one.
    pub revision: i64,
    pub name: String,
    pub icon: Option<String>,
    /// The page it is in; `None` at the top level.
    pub parent: Option<Id>,
}

pub struct Page {
    pub title: String,
    pub icon: Option<String>,
    pub body: String,
    pub parent: Option<Id>,
    /// The stale-edit token: every write adds one.
    pub revision: i64,
}

pub fn corrupt(what: &str) -> sqlx::Error {
    sqlx::Error::Decode(format!("stored {what} is invalid").into())
}

pub fn now() -> i64 {
    TimestampMillis::now().as_millis()
}

/// Begins a write. One runs at a time, so what it read first (the tree, a revision, a limit)
/// still holds when it commits, and its history and changes are the current actor's. Nothing is kept until the caller
/// commits. Inside it, read through the transaction, never the pool.
pub async fn write(pool: &PgPool) -> Result<sqlx::Transaction<'static, sqlx::Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('oxidt-notes:' || current_schema(), 0)), \
         set_config('oxidt_notes.actor', $1, true)",
    )
    .bind(crate::actor::current())
    .execute(&mut *tx)
    .await?;
    Ok(tx)
}

/// Every page and database, oldest first: the order the sidebar shows them in.
pub async fn tree<'c>(db: impl sqlx::PgExecutor<'c>) -> Result<Vec<Node>> {
    let rows = sqlx::query(
        "SELECT id, parent_id, title, icon, false AS is_database, created_at FROM pages \
         WHERE deleted_at IS NULL \
         UNION ALL \
         SELECT id, parent_id, name, icon, true, created_at FROM databases \
         WHERE deleted_at IS NULL \
         ORDER BY created_at, id",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(|row| Node {
            id: row.get("id"),
            parent: row.get("parent_id"),
            kind: if row.get("is_database") {
                NodeKind::Database
            } else {
                NodeKind::Page
            },
            title: row.get("title"),
            icon: row.get("icon"),
        })
        .collect())
}

pub async fn database(pool: &PgPool, id: Id) -> Result<Option<Database>> {
    let row = sqlx::query(
        "SELECT name, icon, parent_id, revision FROM databases WHERE id = $1 AND deleted_at IS NULL",
    )
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|row| Database {
        revision: row.get("revision"),
        name: row.get("name"),
        icon: row.get("icon"),
        parent: row.get("parent_id"),
    }))
}

/// A new database under `parent`, with its title property and a table view.
pub async fn create_database(pool: &PgPool, name: &str, parent: Option<Id>) -> Result<Id> {
    let id = Id::now_v7();
    let mut tx = write(pool).await?;
    insert_database(&mut tx, id, name, parent).await?;
    tx.commit().await?;
    Ok(id)
}

/// [`create_database`], safe to send again with a key; a parent that cannot take it refuses.
pub async fn create_database_once(
    pool: &PgPool,
    name: &str,
    parent: Option<Id>,
    key: Option<Key<'_>>,
) -> Result<Created> {
    let mut tx = write(pool).await?;
    let created = claim(&mut tx, key, Id::now_v7()).await?;
    let Created::New(id) = created else {
        return Ok(created);
    };
    if let Err(error) = check_parent(&tree(&mut *tx).await?, parent) {
        return Ok(Created::Refused(error.to_string()));
    }
    insert_database(&mut tx, id, name, parent).await?;
    tx.commit().await?;
    Ok(created)
}

async fn insert_database(
    tx: &mut sqlx::PgConnection,
    id: Id,
    name: &str,
    parent: Option<Id>,
) -> Result<()> {
    sqlx::query("INSERT INTO databases (id, parent_id, name, created_at) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(parent)
        .bind(name)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO views (id, database_id, name, type, config, position) \
         VALUES ($1, $2, '', 'table', '{}', 0)",
    )
    .bind(Id::now_v7())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO properties (id, database_id, name, type, config, position) \
         VALUES ($1, $2, 'Name', 'title', '{}', 0)",
    )
    .bind(Id::now_v7())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Renames a database and moves it under another page (each `None` keeps it; the name is
/// already checked), both or neither, while it is still at `expected`.
pub async fn update_database(
    pool: &PgPool,
    id: Id,
    expected: i64,
    name: Option<&str>,
    parent: Option<Option<Id>>,
) -> Result<Written> {
    let mut tx = write(pool).await?;
    if let Some(parent) = parent
        && let Err(error) = check_move(&tree(&mut *tx).await?, id, parent)
    {
        return Ok(Written::Refused(error.to_string()));
    }
    let updated = sqlx::query(
        "UPDATE databases SET name = COALESCE($3, name), \
         parent_id = CASE WHEN $4 THEN $5 ELSE parent_id END, revision = revision + 1 \
         WHERE id = $1 AND revision = $2 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(expected)
    .bind(name)
    .bind(parent.is_some())
    .bind(parent.flatten())
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() > 0 {
        tx.commit().await?;
        return Ok(Written::Saved);
    }
    let exists = sqlx::query("SELECT 1 FROM databases WHERE id = $1 AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    Ok(if exists.is_some() {
        Written::Stale
    } else {
        Written::Missing
    })
}

pub async fn rename_database(pool: &PgPool, id: Id, name: &str) -> Result<()> {
    let mut tx = write(pool).await?;
    sqlx::query("UPDATE databases SET name = $2, revision = revision + 1 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn set_database_icon(pool: &PgPool, id: Id, icon: Option<&str>) -> Result<()> {
    let mut tx = write(pool).await?;
    sqlx::query("UPDATE databases SET icon = $2, revision = revision + 1 WHERE id = $1")
        .bind(id)
        .bind(icon)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub use oxidt_notes_core::UNREADABLE_VIEW;

/// A database's views in tab order.
pub async fn views<'c>(
    db: impl sqlx::PgExecutor<'c>,
    database_id: Id,
) -> Result<Vec<DatabaseView>> {
    Ok(views_read(db, database_id).await?.0)
}

/// A database's views in tab order, and why each unreadable one reads as a table with the
/// default settings (an unknown type, settings that do not parse). Reading changes nothing
/// stored; the next change to such a view saves its settings anew.
pub async fn views_read<'c>(
    db: impl sqlx::PgExecutor<'c>,
    database_id: Id,
) -> Result<(Vec<DatabaseView>, HashMap<Id, String>)> {
    let rows = sqlx::query(
        "SELECT id, name, type, config, position FROM views \
         WHERE database_id = $1 ORDER BY position, id",
    )
    .bind(database_id)
    .fetch_all(db)
    .await?;
    let mut unreadable = HashMap::new();
    let views = rows
        .iter()
        .map(|row| {
            let (view, readable) = DatabaseView::read_stored(
                row.get("id"),
                row.get("name"),
                row.get("type"),
                row.get("config"),
                row.get("position"),
            );
            if !readable {
                unreadable.insert(view.id, UNREADABLE_VIEW.to_owned());
            }
            view
        })
        .collect();
    Ok((views, unreadable))
}

/// Adds a view after the others.
pub async fn add_view(
    pool: &PgPool,
    database_id: Id,
    name: &str,
    view_type: ViewType,
    config: &ViewConfig,
) -> Result<Id> {
    let mut tx = write(pool).await?;
    let id = Id::now_v7();
    sqlx::query(
        "INSERT INTO views (id, database_id, name, type, config, position) \
         VALUES ($1, $2, $3, $4, $5, \
            (SELECT COALESCE(MAX(position), 0) + 1 FROM views WHERE database_id = $2))",
    )
    .bind(id)
    .bind(database_id)
    .bind(name)
    .bind(view_type.as_str())
    .bind(serde_json::to_value(config).unwrap_or_default())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn save_view(pool: &PgPool, database_id: Id, id: Id, config: &ViewConfig) -> Result<()> {
    let mut tx = write(pool).await?;
    save_view_in(&mut tx, database_id, id, config).await?;
    tx.commit().await
}

/// [`save_view`] inside `tx`, which the caller commits.
pub async fn save_view_in(
    tx: &mut sqlx::PgConnection,
    database_id: Id,
    id: Id,
    config: &ViewConfig,
) -> Result<()> {
    sqlx::query("UPDATE views SET config = $3 WHERE id = $2 AND database_id = $1")
        .bind(database_id)
        .bind(id)
        .bind(serde_json::to_value(config).unwrap_or_default())
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// Sets the width of `property`'s column in view `id`, kept within the widths a column can
/// have, and nothing else of the view; `false` when the view or the property is not the
/// database's. A view that does not name every property yet names them all first, in the
/// order it shows them, so the columns keep their places (as `ViewConfig::set_shown`).
pub async fn set_column_width(
    pool: &PgPool,
    database_id: Id,
    id: Id,
    property: Id,
    width: u64,
) -> Result<bool> {
    let mut tx = write(pool).await?;
    let Some(row) = sqlx::query(
        "SELECT name, type, config, position FROM views \
         WHERE id = $2 AND database_id = $1 FOR UPDATE",
    )
    .bind(database_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let (mut view, _) = DatabaseView::read_stored(
        id,
        row.get("name"),
        row.get("type"),
        row.get("config"),
        row.get("position"),
    );
    let properties = properties(&mut *tx, database_id).await?;
    if !properties.iter().any(|other| other.id == property) {
        return Ok(false);
    }
    let columns = &mut view.config.columns;
    for other in &properties {
        if !columns.iter().any(|column| column.property_id == other.id) {
            columns.push(other.column());
        }
    }
    for column in columns.iter_mut().filter(|c| c.property_id == property) {
        column.width = ViewColumn::new(property, false, Some(width), false).width;
    }
    save_view_in(&mut tx, database_id, id, &view.config).await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn rename_view(pool: &PgPool, database_id: Id, id: Id, name: &str) -> Result<()> {
    let mut tx = write(pool).await?;
    sqlx::query("UPDATE views SET name = $3 WHERE id = $2 AND database_id = $1")
        .bind(database_id)
        .bind(id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Deletes a view unless it is the database's last; whether it went.
pub async fn delete_view(pool: &PgPool, database_id: Id, id: Id) -> Result<bool> {
    let mut tx = write(pool).await?;
    let deleted = sqlx::query(
        "DELETE FROM views WHERE id = $2 AND database_id = $1 \
         AND (SELECT count(*) FROM views WHERE database_id = $1) > 1",
    )
    .bind(database_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(deleted.rows_affected() > 0)
}

/// A stored property, or why it cannot be read.
fn stored_property(
    row: &sqlx::postgres::PgRow,
) -> std::result::Result<Property, UnreadableProperty> {
    Property::read_stored(
        row.get("id"),
        row.get("name"),
        row.get("type"),
        &row.get::<Value, _>("config"),
        row.get("position"),
    )
}

/// A database's properties it can read, and apart the ones it cannot (see
/// `UnreadableProperty`), each in position order. Reading changes nothing stored.
pub async fn properties_read<'c>(
    db: impl sqlx::PgExecutor<'c>,
    database_id: Id,
) -> Result<(Vec<Property>, Vec<UnreadableProperty>)> {
    let rows = sqlx::query(
        "SELECT id, name, type, config, position FROM properties \
         WHERE database_id = $1 ORDER BY position, id",
    )
    .bind(database_id)
    .fetch_all(db)
    .await?;
    let (mut readable, mut unreadable) = (Vec::new(), Vec::new());
    for row in &rows {
        match stored_property(row) {
            Ok(property) => readable.push(property),
            Err(property) => unreadable.push(property),
        }
    }
    Ok((readable, unreadable))
}

/// A database's readable properties: an unreadable one is left out, as if deleted.
pub async fn properties<'c>(
    db: impl sqlx::PgExecutor<'c>,
    database_id: Id,
) -> Result<Vec<Property>> {
    Ok(properties_read(db, database_id).await?.0)
}

/// Adds a property after the others; its id.
pub async fn add_property(
    pool: &PgPool,
    database_id: Id,
    name: &str,
    kind: &PropertyKind,
) -> Result<Id> {
    let mut tx = write(pool).await?;
    let id = Id::now_v7();
    sqlx::query(
        "INSERT INTO properties (id, database_id, name, type, config, position) \
         VALUES ($1, $2, $3, $4, $5, \
            (SELECT COALESCE(MAX(position), 0) + 1 FROM properties WHERE database_id = $2))",
    )
    .bind(id)
    .bind(database_id)
    .bind(name)
    .bind(kind.property_type().as_str())
    .bind(kind.config_json())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

/// Replaces a property's config (its type stays).
pub async fn set_kind(pool: &PgPool, id: Id, kind: &PropertyKind) -> Result<()> {
    let mut tx = write(pool).await?;
    set_kind_in(&mut tx, id, kind).await?;
    tx.commit().await
}

async fn set_kind_in(tx: &mut sqlx::PgConnection, id: Id, kind: &PropertyKind) -> Result<()> {
    sqlx::query("UPDATE properties SET config = $2 WHERE id = $1")
        .bind(id)
        .bind(kind.config_json())
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// Every database's readable properties, by database: for relation targets and rollup checks.
pub async fn all_properties(pool: &PgPool) -> Result<HashMap<Id, Vec<Property>>> {
    properties_by_database(pool, false).await
}

/// Every database's readable properties, trashed databases included when `with_trashed`.
async fn properties_by_database<'c>(
    db: impl sqlx::PgExecutor<'c>,
    with_trashed: bool,
) -> Result<HashMap<Id, Vec<Property>>> {
    let rows = sqlx::query(
        "SELECT id, database_id, name, type, config, position FROM properties \
         WHERE $1 OR database_id IN (SELECT id FROM databases WHERE deleted_at IS NULL) \
         ORDER BY database_id, position, id",
    )
    .bind(with_trashed)
    .fetch_all(db)
    .await?;
    let mut all: HashMap<Id, Vec<Property>> = HashMap::new();
    // An unreadable property is left out, as if deleted.
    for row in &rows {
        if let Ok(property) = stored_property(row) {
            all.entry(row.get("database_id"))
                .or_default()
                .push(property);
        }
    }
    Ok(all)
}

/// Every database with its name, oldest first: the targets a relation can pick.
pub async fn database_names(pool: &PgPool) -> Result<Vec<(Id, String)>> {
    let rows = sqlx::query(
        "SELECT id, name FROM databases WHERE deleted_at IS NULL ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("id"), row.get("name")))
        .collect())
}

/// The links of a relation property as `(row, related row)` from its own side, in the order
/// they were made: the stored links of a primary property, or its pair's links turned round.
pub async fn links<'c>(
    db: impl sqlx::PgExecutor<'c>,
    property: &Property,
) -> Result<Vec<(Id, Id)>> {
    let PropertyKind::Relation(config) = &property.kind else {
        return Ok(Vec::new());
    };
    let (query, key) = match (config.primary, config.synced_property_id) {
        (false, Some(primary)) => (
            "SELECT related_row_id AS mine, row_id AS theirs FROM links \
             WHERE property_id = $1 AND row_id IN (SELECT id FROM active_rows) \
             AND related_row_id IN (SELECT id FROM active_rows) ORDER BY position",
            primary,
        ),
        _ => (
            "SELECT row_id AS mine, related_row_id AS theirs FROM links \
             WHERE property_id = $1 AND row_id IN (SELECT id FROM active_rows) \
             AND related_row_id IN (SELECT id FROM active_rows) ORDER BY position",
            property.id,
        ),
    };
    let rows = sqlx::query(query).bind(key).fetch_all(db).await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("mine"), row.get("theirs")))
        .collect())
}

/// Puts each relation cell's linked row ids into `rows`' values, as core reads them.
pub async fn fill_relations(
    pool: &PgPool,
    properties: &[Property],
    rows: &mut [DatabaseRow],
) -> Result<()> {
    for property in properties
        .iter()
        .filter(|p| matches!(p.kind, PropertyKind::Relation(_)))
    {
        let mut by_row: HashMap<Id, Vec<Value>> = HashMap::new();
        for (mine, theirs) in links(pool, property).await? {
            by_row
                .entry(mine)
                .or_default()
                .push(Value::String(theirs.to_string()));
        }
        let key = property.id.to_string();
        for row in rows.iter_mut() {
            match by_row.remove(&row.id) {
                Some(ids) => row.values.insert(key.clone(), Value::Array(ids)),
                None => row.values.remove(&key),
            };
        }
    }
    Ok(())
}

/// Locks writes to the relations between two databases for the rest of `tx`: link writes
/// and splitting a pair take it, so one never runs halfway through the other.
pub async fn lock_pair(tx: &mut sqlx::PgConnection, a: Id, b: Id) -> Result<()> {
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("links:{low}:{high}"))
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// A relation property of `database` as it is now, read inside `tx`.
pub async fn relation_in(
    tx: &mut sqlx::PgConnection,
    database: Id,
    id: Id,
) -> Result<Option<RelationConfig>> {
    let row = sqlx::query(
        "SELECT config FROM properties WHERE id = $1 AND database_id = $2 AND type = 'relation'",
    )
    .bind(id)
    .bind(database)
    .fetch_optional(&mut *tx)
    .await?;
    row.map(|row| serde_json::from_value(row.get("config")).map_err(|_| corrupt("relation")))
        .transpose()
}

/// The rows one relation cell links to now, from its own side.
pub async fn row_links<'c>(
    db: impl sqlx::PgExecutor<'c>,
    property: &Property,
    row: Id,
) -> Result<Vec<Id>> {
    Ok(links(db, property)
        .await?
        .into_iter()
        .filter(|(mine, _)| *mine == row)
        .map(|(_, theirs)| theirs)
        .collect())
}

/// Sets the rows a relation cell of `database` links to, from whichever side the property
/// is now. `false` when the row or the property is not in `database`: nothing is written.
/// Ids that are not rows of the target are left out. Writes to the relations between two
/// databases run one at a time, so a cell that links one row at most keeps one, and a
/// write never lands halfway through a pair being split. When the pair's primary links one
/// row at most, a row linked from the synced side leaves its other link.
pub async fn set_links(
    pool: &PgPool,
    database: Id,
    row: Id,
    property: Id,
    related: &[Id],
) -> Result<bool> {
    let mut tx = write(pool).await?;
    let written = set_links_in(&mut tx, database, row, property, related).await?;
    if written {
        tx.commit().await?;
    }
    Ok(written)
}

/// [`set_links`] inside `tx`, which the caller commits.
pub async fn set_links_in(
    tx: &mut sqlx::PgConnection,
    database: Id,
    row: Id,
    property: Id,
    related: &[Id],
) -> Result<bool> {
    let Some(config) = relation_in(tx, database, property).await? else {
        return Ok(false);
    };
    lock_pair(tx, database, config.database_id).await?;
    // Read again under the lock: a pair split meanwhile has changed the shape.
    let Some(config) = relation_in(tx, database, property).await? else {
        return Ok(false);
    };
    let owned = sqlx::query("SELECT 1 FROM active_rows WHERE id = $1 AND database_id = $2")
        .bind(row)
        .bind(database)
        .fetch_optional(&mut *tx)
        .await?;
    if owned.is_none() {
        return Ok(false);
    }
    sqlx::query("UPDATE rows SET revision = revision + 1, updated_at = $2 WHERE id = $1")
        .bind(row)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    // A two-way relation shows on the other side too: the rows it linked and links now
    // change, so their revisions move and a stale write there is refused.
    if config.synced_property_id.is_some() {
        let this_side = Property {
            id: property,
            name: String::new(),
            kind: PropertyKind::Relation(config.clone()),
            position: 0,
        };
        let before = row_links(&mut *tx, &this_side, row).await?;
        let mut touched: Vec<Id> = before;
        touched.extend(related.iter().copied());
        sqlx::query(
            "UPDATE rows SET revision = revision + 1, updated_at = $2 \
             WHERE id = ANY($1) AND database_id = $3",
        )
        .bind(&touched)
        .bind(now())
        .bind(config.database_id)
        .execute(&mut *tx)
        .await?;
    }
    match (config.primary, config.synced_property_id) {
        (false, Some(primary)) => {
            let one_each = relation_in(tx, config.database_id, primary)
                .await?
                .is_some_and(|primary| primary.limit == RelationLimit::One);
            // Links of trashed rows stay, hidden, for a restore.
            sqlx::query(
                "DELETE FROM links WHERE property_id = $1 AND related_row_id = $2 \
                 AND row_id IN (SELECT id FROM active_rows)",
            )
            .bind(primary)
            .bind(row)
            .execute(&mut *tx)
            .await?;
            if one_each {
                sqlx::query("DELETE FROM links WHERE property_id = $1 AND row_id = ANY($2)")
                    .bind(primary)
                    .bind(related)
                    .execute(&mut *tx)
                    .await?;
            }
            sqlx::query(
                "INSERT INTO links (property_id, row_id, related_row_id, position) \
                 SELECT $1, r.id, $2, $4 + array_position($3, r.id) \
                 FROM active_rows r WHERE r.id = ANY($3) AND r.database_id = $5",
            )
            .bind(primary)
            .bind(row)
            .bind(related)
            .bind(now())
            .bind(config.database_id)
            .execute(&mut *tx)
            .await?;
        }
        _ => {
            // Links to trashed rows stay, hidden, for a restore.
            sqlx::query(
                "DELETE FROM links WHERE property_id = $1 AND row_id = $2 \
                 AND related_row_id IN (SELECT id FROM active_rows)",
            )
            .bind(property)
            .bind(row)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO links (property_id, row_id, related_row_id, position) \
                 SELECT $1, $2, r.id, $4 + array_position($3, r.id) \
                 FROM active_rows r WHERE r.id = ANY($3) AND r.database_id = $5",
            )
            .bind(property)
            .bind(row)
            .bind(related)
            .bind(now())
            .bind(config.database_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(true)
}

/// Deletes a property of `database` and its values (the title property stays), in one
/// transaction. A relation goes under its pair's lock: deleting either side of a pair leaves
/// the other as a one-way relation with the pair's links, which move to it, turned round,
/// when the primary goes.
pub async fn delete_property(pool: &PgPool, database: Id, property: Id) -> Result<()> {
    let mut tx = write(pool).await?;
    // A relation whose settings cannot be read goes without its pair's update.
    let relation = match relation_in(&mut tx, database, property).await {
        Err(sqlx::Error::Decode(_)) => None,
        other => other?,
    };
    if let Some(config) = relation {
        lock_pair(&mut tx, database, config.database_id).await?;
        if let Some(config) = relation_in(&mut tx, database, property).await?
            && let Some(other) = config.synced_property_id
            && let Some(other_config) = relation_in(&mut tx, config.database_id, other).await?
        {
            if config.primary {
                sqlx::query(
                    "UPDATE links SET property_id = $2, row_id = related_row_id, \
                     related_row_id = row_id WHERE property_id = $1",
                )
                .bind(property)
                .bind(other)
                .execute(&mut *tx)
                .await?;
            }
            sqlx::query("UPDATE properties SET config = $2 WHERE id = $1")
                .bind(other)
                .bind(PropertyKind::Relation(other_config.one_way()).config_json())
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query("DELETE FROM properties WHERE id = $2 AND database_id = $1 AND type <> 'title'")
        .bind(database)
        .bind(property)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn rename_property(pool: &PgPool, database_id: Id, id: Id, name: &str) -> Result<()> {
    let mut tx = write(pool).await?;
    sqlx::query("UPDATE properties SET name = $3 WHERE id = $2 AND database_id = $1")
        .bind(database_id)
        .bind(id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// The rows in manual order, with their stored values.
/// The first `limit` rows of `database_id` whose title contains `query` (ignoring case),
/// those starting with it first, then by title: a picker's choices, one page.
pub async fn row_choices(
    pool: &PgPool,
    database_id: Id,
    query: &str,
    limit: i64,
) -> Result<Vec<(Id, String)>> {
    let escaped = query
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let pattern = format!("%{escaped}%");
    let rows = sqlx::query(
        "SELECT id, title FROM active_rows WHERE database_id = $1 AND title ILIKE $2 \
         ORDER BY (title ILIKE $3) DESC, lower(title), id LIMIT $4",
    )
    .bind(database_id)
    .bind(&pattern)
    .bind(format!("{escaped}%"))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("id"), row.get("title")))
        .collect())
}

/// The rows of `database_id` with these ids, as [`rows`] reads them: what a relation links to,
/// without the rest of its database.
pub async fn rows_by_ids(pool: &PgPool, database_id: Id, ids: &[Id]) -> Result<Vec<DatabaseRow>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    // The revisions first: with a value newer than its revision a write is refused as
    // stale; the other way round it would overwrite a change nobody showed.
    let rows = sqlx::query(
        "SELECT id, title, position, created_at, updated_at, revision, \
         body <> '' AS has_content FROM active_rows WHERE database_id = $1 AND id = ANY($2) \
         ORDER BY position, id",
    )
    .bind(database_id)
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut values: BTreeMap<Id, BTreeMap<String, Value>> = BTreeMap::new();
    for row in sqlx::query(
        "SELECT v.row_id, v.property_id, v.value FROM row_values v \
         JOIN active_rows r ON r.id = v.row_id WHERE r.database_id = $1 AND r.id = ANY($2)",
    )
    .bind(database_id)
    .bind(ids)
    .fetch_all(pool)
    .await?
    {
        values.entry(row.get("row_id")).or_default().insert(
            row.get::<Id, _>("property_id").to_string(),
            row.get("value"),
        );
    }
    Ok(rows
        .iter()
        .map(|row| stored_row(row, &mut values))
        .collect())
}

/// One row from a `rows`-shaped query, with its values.
fn stored_row(
    row: &sqlx::postgres::PgRow,
    values: &mut BTreeMap<Id, BTreeMap<String, Value>>,
) -> DatabaseRow {
    // Accounts are the app's; who wrote what is in the version history, by name.
    let nobody = Id::nil();
    let id: Id = row.get("id");
    DatabaseRow {
        id,
        title: row.get("title"),
        icon: None,
        position: row.get("position"),
        version: u64::try_from(row.get::<i64, _>("revision")).unwrap_or_default(),
        created_at: TimestampMillis::from_millis(row.get("created_at")),
        created_by: nobody,
        updated_at: TimestampMillis::from_millis(row.get("updated_at")),
        updated_by: nobody,
        has_content: row.get("has_content"),
        values: values.remove(&id).unwrap_or_default(),
        hidden_links: BTreeMap::new(),
        preview: None,
    }
}

pub async fn rows(pool: &PgPool, database_id: Id) -> Result<Vec<DatabaseRow>> {
    // The revisions first: with a value newer than its revision a write is refused as
    // stale; the other way round it would overwrite a change nobody showed.
    let rows = sqlx::query(
        "SELECT id, title, position, created_at, updated_at, revision, \
         body <> '' AS has_content FROM active_rows WHERE database_id = $1 \
         ORDER BY position, id",
    )
    .bind(database_id)
    .fetch_all(pool)
    .await?;
    let mut values: BTreeMap<Id, BTreeMap<String, Value>> = BTreeMap::new();
    for row in sqlx::query(
        "SELECT v.row_id, v.property_id, v.value FROM row_values v \
         JOIN active_rows r ON r.id = v.row_id WHERE r.database_id = $1",
    )
    .bind(database_id)
    .fetch_all(pool)
    .await?
    {
        values.entry(row.get("row_id")).or_default().insert(
            row.get::<Id, _>("property_id").to_string(),
            row.get("value"),
        );
    }
    Ok(rows
        .iter()
        .map(|row| stored_row(row, &mut values))
        .collect())
}

/// Adds a row after the others.
pub async fn add_row(pool: &PgPool, database_id: Id, title: &str) -> Result<Id> {
    let id = Id::now_v7();
    let mut tx = write(pool).await?;
    add_row_in(&mut tx, database_id, id, title).await?;
    tx.commit().await?;
    Ok(id)
}

/// [`add_row`] inside `tx`, which the caller commits.
pub(crate) async fn add_row_in(
    tx: &mut sqlx::PgConnection,
    database_id: Id,
    id: Id,
    title: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO rows (id, database_id, title, position, created_at, updated_at) \
         VALUES ($1, $2, $3, \
            (SELECT COALESCE(MAX(position), 0) + 1 FROM rows WHERE database_id = $2), $4, $4)",
    )
    .bind(id)
    .bind(database_id)
    .bind(title)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// What a write that names a revision came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Written {
    Saved,
    /// The row or page changed since that revision; nothing was written.
    Stale,
    /// Not there (or not in the database named).
    Missing,
    /// It cannot go under the page named, and why; nothing was written.
    Refused(String),
}

/// Saves a row's title and field values inside `tx`, which the caller commits. With
/// `expected`, only while the row is still at that revision.
pub async fn save_row_in(
    tx: &mut sqlx::PgConnection,
    database_id: Id,
    id: Id,
    title: &str,
    values: &[(Id, Option<Value>)],
    expected: Option<i64>,
) -> Result<Written> {
    let current: Option<i64> = sqlx::query_scalar(
        "SELECT revision FROM rows WHERE id = $2 AND database_id = $1 AND deleted_at IS NULL \
         AND id IN (SELECT id FROM active_rows) FOR UPDATE",
    )
    .bind(database_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(current) = current else {
        return Ok(Written::Missing);
    };
    if expected.is_some_and(|expected| expected != current) {
        return Ok(Written::Stale);
    }
    sqlx::query(
        "UPDATE rows SET title = $3, updated_at = $4, revision = revision + 1 \
         WHERE id = $2 AND database_id = $1",
    )
    .bind(database_id)
    .bind(id)
    .bind(title)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    for (property_id, value) in values {
        match value {
            Some(value) => {
                sqlx::query(
                    "INSERT INTO row_values (row_id, property_id, value) VALUES ($1, $2, $3) \
                     ON CONFLICT (row_id, property_id) DO UPDATE SET value = EXCLUDED.value",
                )
                .bind(id)
                .bind(property_id)
                .bind(value)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM row_values WHERE row_id = $1 AND property_id = $2")
                    .bind(id)
                    .bind(property_id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    record_row(tx, database_id, id, VersionKind::Edit).await?;
    Ok(Written::Saved)
}

/// What a write that names the value its editor showed (a `value_tag`) came to.
#[derive(Debug, PartialEq, Eq)]
pub enum CellWrite {
    /// Written; the tag of the value now stored, for the editor's next save.
    Saved { base: String },
    /// The stored value is no longer the one the editor showed; nothing was written. The
    /// tag of the value stored now (a save naming it replaces that value knowingly), and that
    /// value, so the editor can say what it is.
    Changed {
        base: String,
        current: Option<Value>,
    },
    /// The stored body was changed by someone else meanwhile, on other lines than the
    /// writer's: both changes are now stored (`text`, tagged `base`). Only a body save that
    /// sends the text it started from comes to this (`merge_body`).
    Merged { base: String, text: String },
    /// The row is not in the database.
    Missing,
}

/// A body save whose `base` is stale, merged with what is stored now (`current`) when the
/// writer sent the text it started from (`base_text`); `None` when it cannot be: the edits
/// touch the same lines, or the result would be too long.
///
/// `base_text` is the writer's word, and it is trusted for nothing but merging this one
/// save. The stale check stays on the tag (`base`), and what is stored now is read here, under
/// the row lock, never from the request. A forged `base_text` only decides which stored lines
/// the writer's text counts as having changed: at worst it drops someone else's lines, which
/// the writer can already do on purpose by replacing the whole body ("Use mine" sends the
/// current tag); a wrong one otherwise only makes the forger's own save merge badly or come
/// back as a conflict. So it gives no writer a power they did not have, and an honest
/// client's merge never loses a line someone else changed.
fn merge_body(current: Option<&Value>, mine: &str, base_text: Option<&str>) -> Option<String> {
    let theirs = current?.as_str()?;
    match oxidt_notes_core::merge::merge(base_text?, theirs, mine) {
        oxidt_notes_core::merge::Merged::Clean(text) => oxidt_notes_core::tree::body(&text).ok(),
        oxidt_notes_core::merge::Merged::Conflict => None,
    }
}

/// Locks a row of `database_id` and reads one of its texts (`title` or `body`) or a value
/// (`property`), as the JSON a tag is taken of; `None` when the row is not there.
async fn lock_cell(
    tx: &mut sqlx::PgConnection,
    database_id: Id,
    id: Id,
    property: Option<Id>,
    text: &str,
) -> Result<Option<Option<Value>>> {
    let row = sqlx::query(&format!(
        "SELECT r.{text} AS text, v.value FROM rows r \
         LEFT JOIN row_values v ON v.row_id = r.id AND v.property_id = $3 \
         WHERE r.id = $2 AND r.database_id = $1 AND r.id IN (SELECT id FROM active_rows) \
         FOR UPDATE OF r"
    ))
    .bind(database_id)
    .bind(id)
    .bind(property)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(row.map(|row| match property {
        Some(_) => row.get::<Option<Value>, _>("value"),
        None => Some(Value::String(row.get("text"))),
    }))
}

/// Whether a write may go: the row is there, and `base`, when given, is the tag of what is
/// stored now, or the write stores what is there already (`new`, its tag), which loses
/// nothing. `Err` is the answer to give.
fn check_base(
    current: Option<Option<Value>>,
    base: Option<&str>,
    new: &str,
) -> std::result::Result<(), CellWrite> {
    let Some(current) = current else {
        return Err(CellWrite::Missing);
    };
    let tag = value_tag(current.as_ref());
    match base {
        Some(base) if base != tag && new != tag => Err(CellWrite::Changed { base: tag, current }),
        _ => Ok(()),
    }
}

/// Sets one value of a row; `None` clears it. With `base`, only while the stored value is
/// still the one with that tag.
pub async fn set_value(
    pool: &PgPool,
    database_id: Id,
    id: Id,
    property_id: Id,
    value: Option<&Value>,
    base: Option<&str>,
) -> Result<CellWrite> {
    let mut tx = write(pool).await?;
    let current = lock_cell(&mut tx, database_id, id, Some(property_id), "title").await?;
    if let Err(answer) = check_base(current, base, &value_tag(value)) {
        return Ok(answer);
    }
    sqlx::query("UPDATE rows SET updated_at = $2, revision = revision + 1 WHERE id = $1")
        .bind(id)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    match value {
        Some(value) => {
            sqlx::query(
                "INSERT INTO row_values (row_id, property_id, value) VALUES ($1, $2, $3) \
                 ON CONFLICT (row_id, property_id) DO UPDATE SET value = EXCLUDED.value",
            )
            .bind(id)
            .bind(property_id)
            .bind(value)
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM row_values WHERE row_id = $1 AND property_id = $2")
                .bind(id)
                .bind(property_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    record_row(&mut tx, database_id, id, VersionKind::Edit).await?;
    tx.commit().await?;
    Ok(CellWrite::Saved {
        base: value_tag(value),
    })
}

/// Sets a row's title (`text` = "title") or body ("body"), with `base` as for [`set_value`];
/// a stale body is merged when `base_text` allows (`merge_body`).
async fn set_row_text(
    pool: &PgPool,
    database_id: Id,
    id: Id,
    text: &str,
    value: &str,
    base: Option<&str>,
    base_text: Option<&str>,
) -> Result<CellWrite> {
    let mut tx = write(pool).await?;
    let current = lock_cell(&mut tx, database_id, id, None, text).await?;
    let new = value_tag(Some(&Value::String(value.to_owned())));
    let mut merged = None;
    if let Err(answer) = check_base(current, base, &new) {
        let CellWrite::Changed { current, .. } = &answer else {
            return Ok(answer);
        };
        match (text == "body")
            .then(|| merge_body(current.as_ref(), value, base_text))
            .flatten()
        {
            // Mine was in theirs already: nothing to write.
            Some(text) if current.as_ref().and_then(Value::as_str) == Some(text.as_str()) => {
                return Ok(CellWrite::Merged {
                    base: value_tag(current.as_ref()),
                    text,
                });
            }
            Some(text) => merged = Some(text),
            None => {
                // The refused text stays in the history as a conflict copy: the row as it
                // is, with this title or body.
                if let Some(mut copy) = row_snapshot_now(&mut tx, database_id, id).await? {
                    if text == "title" {
                        value.clone_into(&mut copy.title);
                    } else {
                        value.clone_into(&mut copy.body);
                    }
                    let vals = serde_json::to_value(&copy).unwrap_or_default();
                    record_conflict(&mut tx, id, &copy.title, &copy.body, Some(vals)).await?;
                    tx.commit().await?;
                }
                return Ok(answer);
            }
        }
    }
    let value = merged.as_deref().unwrap_or(value);
    sqlx::query(&format!(
        "UPDATE rows SET {text} = $2, updated_at = $3, revision = revision + 1 WHERE id = $1"
    ))
    .bind(id)
    .bind(value)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    record_row(&mut tx, database_id, id, VersionKind::Edit).await?;
    tx.commit().await?;
    let base = value_tag(Some(&Value::String(value.to_owned())));
    Ok(match merged {
        Some(text) => CellWrite::Merged { base, text },
        None => CellWrite::Saved { base },
    })
}

/// Sets a row's title, with `base` as for [`set_value`].
pub async fn set_row_title(
    pool: &PgPool,
    database_id: Id,
    id: Id,
    title: &str,
    base: Option<&str>,
) -> Result<CellWrite> {
    set_row_text(pool, database_id, id, "title", title, base, None).await
}

/// A row's body (Markdown), or `None` when the row is not in `database_id`.
pub async fn row_body(pool: &PgPool, database_id: Id, id: Id) -> Result<Option<String>> {
    sqlx::query_scalar("SELECT body FROM active_rows WHERE id = $2 AND database_id = $1")
        .bind(database_id)
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// Sets a row's body, which `tree::body` has checked, with `base` as for [`set_value`]. A
/// stale save that sends the text it started from (`base_text`) is merged with the stored
/// body when the two edits touch different lines ([`CellWrite::Merged`]).
pub async fn set_row_body(
    pool: &PgPool,
    database_id: Id,
    id: Id,
    body: &str,
    base: Option<&str>,
    base_text: Option<&str>,
) -> Result<CellWrite> {
    set_row_text(pool, database_id, id, "body", body, base, base_text).await
}

/// A row by id, wherever it is: its database, title, body and revision.
pub async fn row_text(pool: &PgPool, id: Id) -> Result<Option<RowText>> {
    let row =
        sqlx::query("SELECT database_id, title, body, revision FROM active_rows WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|row| RowText {
        database: row.get("database_id"),
        title: row.get("title"),
        body: row.get("body"),
        revision: row.get("revision"),
    }))
}

pub struct RowText {
    pub database: Id,
    pub title: String,
    pub body: String,
    pub revision: i64,
}

/// Sets a row's title and body (each `None` keeps it, both already checked) while it is still
/// at `expected`.
pub async fn update_row_text(
    pool: &PgPool,
    id: Id,
    expected: i64,
    title: Option<&str>,
    body: Option<&str>,
) -> Result<Written> {
    let mut tx = write(pool).await?;
    let database: Option<Id> = sqlx::query_scalar(
        "UPDATE rows SET title = COALESCE($3, title), body = COALESCE($4, body), \
         updated_at = $5, revision = revision + 1 WHERE id = $1 AND revision = $2 \
         AND id IN (SELECT id FROM active_rows) RETURNING database_id",
    )
    .bind(id)
    .bind(expected)
    .bind(title)
    .bind(body)
    .bind(now())
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(database) = database {
        record_row(&mut tx, database, id, VersionKind::Edit).await?;
        tx.commit().await?;
        return Ok(Written::Saved);
    }
    let exists = sqlx::query("SELECT 1 FROM active_rows WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    Ok(if exists.is_some() {
        Written::Stale
    } else {
        Written::Missing
    })
}

/// How many links a row has, from its own relations or to it from others (a self-link counts
/// once).
pub async fn row_link_count(pool: &PgPool, row: Id) -> Result<i64> {
    sqlx::query_scalar(
        "SELECT count(*) FROM links WHERE (row_id = $1 OR related_row_id = $1) \
         AND row_id IN (SELECT id FROM active_rows) \
         AND related_row_id IN (SELECT id FROM active_rows)",
    )
    .bind(row)
    .fetch_one(pool)
    .await
}

/// Deletes a row for good, without the trash: only for undoing a row just made.
pub async fn delete_row(pool: &PgPool, database_id: Id, id: Id) -> Result<bool> {
    let mut tx = write(pool).await?;
    let deleted = sqlx::query("DELETE FROM rows WHERE id = $2 AND database_id = $1")
        .bind(database_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(deleted.rows_affected() > 0)
}

pub async fn page(pool: &PgPool, id: Id) -> Result<Option<Page>> {
    let row = sqlx::query(
        "SELECT title, icon, body, parent_id, revision FROM pages WHERE id = $1 AND deleted_at IS NULL",
    )
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|row| Page {
        title: row.get("title"),
        icon: row.get("icon"),
        body: row.get("body"),
        parent: row.get("parent_id"),
        revision: row.get("revision"),
    }))
}

/// A new, empty page under `parent`.
pub async fn create_page(pool: &PgPool, parent: Option<Id>) -> Result<Id> {
    let mut tx = write(pool).await?;
    let id = Id::now_v7();
    sqlx::query("INSERT INTO pages (id, parent_id, title, created_at) VALUES ($1, $2, '', $3)")
        .bind(id)
        .bind(parent)
        .bind(now())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(id)
}

/// A new page with its text (both already checked by `tree`), safe to send again with a key;
/// a parent that cannot take it refuses.
pub async fn create_page_once(
    pool: &PgPool,
    parent: Option<Id>,
    title: &str,
    body: &str,
    key: Option<Key<'_>>,
) -> Result<Created> {
    let mut tx = write(pool).await?;
    let created = claim(&mut tx, key, Id::now_v7()).await?;
    let Created::New(id) = created else {
        return Ok(created);
    };
    if let Err(error) = check_parent(&tree(&mut *tx).await?, parent) {
        return Ok(Created::Refused(error.to_string()));
    }
    sqlx::query(
        "INSERT INTO pages (id, parent_id, title, body, created_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(parent)
    .bind(title)
    .bind(body)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    if !title.is_empty() || !body.is_empty() {
        record_page(&mut tx, id, VersionKind::Edit).await?;
    }
    tx.commit().await?;
    Ok(created)
}

/// Sets a page's title (`text` = "title") or body ("body"), with `base` as for [`set_value`];
/// a stale body is merged when `base_text` allows (`merge_body`).
async fn set_page_text(
    pool: &PgPool,
    id: Id,
    text: &str,
    value: &str,
    base: Option<&str>,
    base_text: Option<&str>,
) -> Result<CellWrite> {
    let mut tx = write(pool).await?;
    let current: Option<String> = sqlx::query_scalar(&format!(
        "SELECT {text} FROM pages WHERE id = $1 AND deleted_at IS NULL FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let new = value_tag(Some(&Value::String(value.to_owned())));
    let mut merged = None;
    if let Err(answer) = check_base(current.map(|text| Some(Value::String(text))), base, &new) {
        let CellWrite::Changed { current, .. } = &answer else {
            return Ok(answer);
        };
        match (text == "body")
            .then(|| merge_body(current.as_ref(), value, base_text))
            .flatten()
        {
            // Mine was in theirs already: nothing to write.
            Some(text) if current.as_ref().and_then(Value::as_str) == Some(text.as_str()) => {
                return Ok(CellWrite::Merged {
                    base: value_tag(current.as_ref()),
                    text,
                });
            }
            Some(text) => merged = Some(text),
            None => {
                if let Some(page) = sqlx::query("SELECT title, body FROM pages WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?
                {
                    let (mut title, mut body): (String, String) =
                        (page.get("title"), page.get("body"));
                    if text == "title" {
                        value.clone_into(&mut title);
                    } else {
                        value.clone_into(&mut body);
                    }
                    record_conflict(&mut tx, id, &title, &body, None).await?;
                    tx.commit().await?;
                }
                return Ok(answer);
            }
        }
    }
    let value = merged.as_deref().unwrap_or(value);
    sqlx::query(&format!(
        "UPDATE pages SET {text} = $2, revision = revision + 1 WHERE id = $1"
    ))
    .bind(id)
    .bind(value)
    .execute(&mut *tx)
    .await?;
    record_page(&mut tx, id, VersionKind::Edit).await?;
    tx.commit().await?;
    let base = value_tag(Some(&Value::String(value.to_owned())));
    Ok(match merged {
        Some(text) => CellWrite::Merged { base, text },
        None => CellWrite::Saved { base },
    })
}

/// Sets a page's title, with `base` as for [`set_value`].
pub async fn set_page_title(
    pool: &PgPool,
    id: Id,
    title: &str,
    base: Option<&str>,
) -> Result<CellWrite> {
    set_page_text(pool, id, "title", title, base, None).await
}

/// Sets a page's body, with `base` as for [`set_value`] and `base_text` as for
/// [`set_row_body`].
pub async fn set_page_body(
    pool: &PgPool,
    id: Id,
    body: &str,
    base: Option<&str>,
    base_text: Option<&str>,
) -> Result<CellWrite> {
    set_page_text(pool, id, "body", body, base, base_text).await
}

pub async fn set_page_icon(pool: &PgPool, id: Id, icon: Option<&str>) -> Result<()> {
    let mut tx = write(pool).await?;
    sqlx::query("UPDATE pages SET icon = $2, revision = revision + 1 WHERE id = $1")
        .bind(id)
        .bind(icon)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn move_page(pool: &PgPool, id: Id, parent: Option<Id>) -> Result<()> {
    let mut tx = write(pool).await?;
    // Checked by the caller for its message; a place that went meanwhile moves nothing.
    if check_move(&tree(&mut *tx).await?, id, parent).is_err() {
        return Ok(());
    }
    sqlx::query("UPDATE pages SET parent_id = $2, revision = revision + 1 WHERE id = $1")
        .bind(id)
        .bind(parent)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn move_database(pool: &PgPool, id: Id, parent: Option<Id>) -> Result<()> {
    let mut tx = write(pool).await?;
    // Checked by the caller for its message; a place that went meanwhile moves nothing.
    if check_move(&tree(&mut *tx).await?, id, parent).is_err() {
        return Ok(());
    }
    sqlx::query("UPDATE databases SET parent_id = $2, revision = revision + 1 WHERE id = $1")
        .bind(id)
        .bind(parent)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

/// Sets a page's title and body and moves it under another page (each `None` keeps it, the
/// texts already checked by `tree`), all or nothing, while it is still at `expected`.
pub async fn update_page(
    pool: &PgPool,
    id: Id,
    expected: i64,
    title: Option<&str>,
    body: Option<&str>,
    parent: Option<Option<Id>>,
) -> Result<Written> {
    let mut tx = write(pool).await?;
    if let Some(parent) = parent
        && let Err(error) = check_move(&tree(&mut *tx).await?, id, parent)
    {
        return Ok(Written::Refused(error.to_string()));
    }
    let updated = sqlx::query(
        "UPDATE pages SET title = COALESCE($3, title), body = COALESCE($4, body), \
         parent_id = CASE WHEN $5 THEN $6 ELSE parent_id END, revision = revision + 1 \
         WHERE id = $1 AND revision = $2 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(expected)
    .bind(title)
    .bind(body)
    .bind(parent.is_some())
    .bind(parent.flatten())
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() > 0 {
        if title.is_some() || body.is_some() {
            record_page(&mut tx, id, VersionKind::Edit).await?;
        }
        tx.commit().await?;
        return Ok(Written::Saved);
    }
    let exists = sqlx::query("SELECT 1 FROM pages WHERE id = $1 AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    Ok(if exists.is_some() {
        Written::Stale
    } else {
        Written::Missing
    })
}

// ── Version history (oxidt_notes_core::history): pages and rows, recorded inside each
//    write's transaction, folded per actor within five minutes, at most `KEPT_VERSIONS`. ──

/// One version, without its content.
pub struct VersionMeta {
    pub id: Id,
    pub kind: VersionKind,
    pub actor: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// One version with what it holds: a page's title and body, or a row's snapshot.
pub struct Version {
    pub meta: VersionMeta,
    pub title: String,
    pub body: String,
    pub snapshot: Option<RowSnapshot>,
}

fn version_meta(row: &sqlx::postgres::PgRow) -> Result<VersionMeta> {
    Ok(VersionMeta {
        id: row.get("id"),
        kind: VersionKind::parse(row.get("kind")).ok_or_else(|| corrupt("version kind"))?,
        actor: row.get("actor"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

/// Adds a version of `node`, or folds an edit into the latest one (`history::folds`), then
/// keeps the newest `KEPT_VERSIONS`.
async fn record(
    conn: &mut sqlx::PgConnection,
    node: Id,
    kind: VersionKind,
    title: &str,
    body: &str,
    vals: Option<Value>,
    restored_from: Option<Id>,
) -> Result<()> {
    let actor = crate::actor::current();
    let at = now();
    let latest = sqlx::query(
        "SELECT id, kind, actor, created_at, updated_at FROM versions WHERE node_id = $1 \
         ORDER BY created_at DESC, id DESC LIMIT 1 FOR UPDATE",
    )
    .bind(node)
    .fetch_optional(&mut *conn)
    .await?;
    if kind == VersionKind::Edit
        && let Some(latest) = &latest
        && let Ok(meta) = version_meta(latest)
        && folds(meta.kind, meta.created_at, &meta.actor, &actor, at)
    {
        sqlx::query(
            "UPDATE versions SET title = $2, body = $3, vals = $4, updated_at = $5 WHERE id = $1",
        )
        .bind(meta.id)
        .bind(title)
        .bind(body)
        .bind(vals)
        .bind(at)
        .execute(&mut *conn)
        .await?;
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO versions (id, node_id, kind, title, body, vals, actor, created_at, \
         updated_at, restored_from) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9)",
    )
    .bind(Id::now_v7())
    .bind(node)
    .bind(kind.as_str())
    .bind(title)
    .bind(body)
    .bind(vals)
    .bind(actor)
    .bind(at)
    .bind(restored_from)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "DELETE FROM versions WHERE node_id = $1 AND id NOT IN (SELECT id FROM versions \
         WHERE node_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2)",
    )
    .bind(node)
    .bind(i64::try_from(KEPT_VERSIONS).unwrap_or(i64::MAX))
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Keeps a text that lost a conflict as a `conflict` version, once: the same copy again adds
/// nothing.
async fn record_conflict(
    conn: &mut sqlx::PgConnection,
    node: Id,
    title: &str,
    body: &str,
    vals: Option<Value>,
) -> Result<()> {
    let kept: Option<Id> = sqlx::query_scalar(
        "SELECT id FROM versions WHERE node_id = $1 AND kind = 'conflict' AND title = $2 \
         AND body = $3 LIMIT 1",
    )
    .bind(node)
    .bind(title)
    .bind(body)
    .fetch_optional(&mut *conn)
    .await?;
    if kept.is_some() {
        return Ok(());
    }
    record(conn, node, VersionKind::Conflict, title, body, vals, None).await
}

/// Records a page as it is now.
pub async fn record_page(conn: &mut sqlx::PgConnection, id: Id, kind: VersionKind) -> Result<()> {
    let Some(row) = sqlx::query("SELECT title, body FROM pages WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(());
    };
    let (title, body): (String, String) = (row.get("title"), row.get("body"));
    record(conn, id, kind, &title, &body, None, None).await
}

/// A row's snapshot as it is now, or `None` when it is not in `database`.
pub async fn row_snapshot_now(
    conn: &mut sqlx::PgConnection,
    database: Id,
    id: Id,
) -> Result<Option<RowSnapshot>> {
    let Some(row) = sqlx::query("SELECT title, body FROM rows WHERE id = $1 AND database_id = $2")
        .bind(id)
        .bind(database)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let values: BTreeMap<String, Value> =
        sqlx::query("SELECT property_id, value FROM row_values WHERE row_id = $1")
            .bind(id)
            .fetch_all(&mut *conn)
            .await?
            .iter()
            .map(|v| (v.get::<Id, _>("property_id").to_string(), v.get("value")))
            .collect();
    let properties = properties(&mut *conn, database).await?;
    Ok(Some(snapshot_of(
        &properties,
        row.get("title"),
        row.get("body"),
        &values,
    )))
}

/// Records a row as it is now.
pub async fn record_row(
    conn: &mut sqlx::PgConnection,
    database: Id,
    id: Id,
    kind: VersionKind,
) -> Result<()> {
    let Some(snapshot) = row_snapshot_now(conn, database, id).await? else {
        return Ok(());
    };
    let vals = serde_json::to_value(&snapshot).unwrap_or_default();
    record(
        conn,
        id,
        kind,
        &snapshot.title,
        &snapshot.body,
        Some(vals),
        None,
    )
    .await
}

/// A page's or row's versions, newest first.
pub async fn versions(pool: &PgPool, node: Id) -> Result<Vec<VersionMeta>> {
    sqlx::query(
        "SELECT id, kind, actor, created_at, updated_at FROM versions WHERE node_id = $1 \
         ORDER BY created_at DESC, id DESC",
    )
    .bind(node)
    .fetch_all(pool)
    .await?
    .iter()
    .map(version_meta)
    .collect()
}

/// One version of `node`.
pub async fn version(pool: &PgPool, node: Id, id: Id) -> Result<Option<Version>> {
    let Some(row) = sqlx::query(
        "SELECT id, kind, actor, created_at, updated_at, title, body, vals FROM versions \
         WHERE node_id = $1 AND id = $2",
    )
    .bind(node)
    .bind(id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(Version {
        meta: version_meta(&row)?,
        title: row.get("title"),
        body: row.get("body"),
        snapshot: row
            .get::<Option<Value>, _>("vals")
            .and_then(|vals| serde_json::from_value(vals).ok()),
    }))
}

/// Restores a page to `version`: its title and body come back, and the restore is a new
/// version; history is not rewritten. `false` when either is not there.
pub async fn restore_page(pool: &PgPool, page: Id, version: Id) -> Result<bool> {
    let Some(old) = self::version(pool, page, version).await? else {
        return Ok(false);
    };
    let mut tx = write(pool).await?;
    let updated = sqlx::query(
        "UPDATE pages SET title = $2, body = $3, revision = revision + 1 \
         WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(page)
    .bind(&old.title)
    .bind(&old.body)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Ok(false);
    }
    record(
        &mut tx,
        page,
        VersionKind::Restore,
        &old.title,
        &old.body,
        None,
        Some(version),
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Restores a row to `version` by `history::restore_plan` under today's properties; the
/// sentences say what it left alone. `None` when either is not there.
pub async fn restore_row(
    pool: &PgPool,
    database: Id,
    row: Id,
    version: Id,
) -> Result<Option<Vec<String>>> {
    let Some(old) = self::version(pool, row, version).await? else {
        return Ok(None);
    };
    let snapshot = old.snapshot.unwrap_or_default();
    let mut tx = write(pool).await?;
    let properties = properties(&mut *tx, database).await?;
    let plan = restore_plan(&properties, &snapshot);
    let updated = sqlx::query(
        "UPDATE rows SET title = $3, body = $4, updated_at = $5, revision = revision + 1 \
         WHERE id = $2 AND database_id = $1 AND id IN (SELECT id FROM active_rows)",
    )
    .bind(database)
    .bind(row)
    .bind(&snapshot.title)
    .bind(&snapshot.body)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Ok(None);
    }
    for (property, value) in &plan.values {
        match value {
            Some(value) => {
                sqlx::query(
                    "INSERT INTO row_values (row_id, property_id, value) VALUES ($1, $2, $3) \
                     ON CONFLICT (row_id, property_id) DO UPDATE SET value = EXCLUDED.value",
                )
                .bind(row)
                .bind(property)
                .bind(value)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM row_values WHERE row_id = $1 AND property_id = $2")
                    .bind(row)
                    .bind(property)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    let now_snapshot = row_snapshot_now(&mut tx, database, row)
        .await?
        .unwrap_or_default();
    let vals = serde_json::to_value(&now_snapshot).unwrap_or_default();
    record(
        &mut tx,
        row,
        VersionKind::Restore,
        &now_snapshot.title,
        &now_snapshot.body,
        Some(vals),
        Some(version),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(plan.skipped))
}

// ── Trash: a delete moves a node to the trash as one batch (`trash_root_id`): a page with its
//    active descendants, a database, or a row. Ordinary reads skip trashed things; restore
//    and purge act on the exact batch; something trashed earlier keeps its own batch. ──

/// One batch in the trash, by its root.
pub struct TrashEntry {
    pub id: Id,
    /// "page", "database" or "row".
    pub kind: &'static str,
    pub title: String,
    pub deleted_at: i64,
    /// The pages and databases trashed with it.
    pub inside: i64,
    /// A row's database, and its name.
    pub database: Option<(Id, String)>,
}

/// What a restore came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Restored {
    /// Back; `top_level` when its parent is gone or still trashed, so it came back at the top.
    Back { top_level: bool },
    /// Not restored, and why (a row whose database is in the trash).
    Blocked(String),
    /// Not in the trash.
    Missing,
}

/// Moves a row of `database_id` to the trash; `false` when it is not there or already trashed.
pub async fn trash_row(pool: &PgPool, database_id: Id, id: Id) -> Result<bool> {
    let mut tx = write(pool).await?;
    let trashed = sqlx::query(
        "UPDATE rows SET deleted_at = $3, trash_root_id = id WHERE id = $2 AND database_id = $1 \
         AND id IN (SELECT id FROM active_rows)",
    )
    .bind(database_id)
    .bind(id)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(trashed.rows_affected() > 0)
}

/// Moves a page (with its active descendants), a database or a row to the trash; `false`
/// when it is not there or already trashed.
pub async fn trash(pool: &PgPool, id: Id) -> Result<bool> {
    let at = now();
    let database: Option<Id> =
        sqlx::query_scalar("SELECT database_id FROM active_rows WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    if let Some(database) = database {
        return trash_row(pool, database, id).await;
    }
    let mut tx = write(pool).await?;
    let nodes = tree(&mut *tx).await?;
    if !nodes.iter().any(|node| node.id == id) {
        return Ok(false);
    }
    let mut batch = oxidt_notes_core::tree::descendants(&nodes, id);
    batch.push(id);
    for table in ["pages", "databases"] {
        sqlx::query(&format!(
            "UPDATE {table} SET deleted_at = $2, trash_root_id = $3 \
             WHERE id = ANY($1) AND deleted_at IS NULL"
        ))
        .bind(&batch)
        .bind(at)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// The trash's batches by their roots, newest first.
pub async fn trash_list(pool: &PgPool) -> Result<Vec<TrashEntry>> {
    let rows = sqlx::query(
        "SELECT id, 'page' AS kind, title, deleted_at, NULL::uuid AS database_id, \
            NULL::text AS database_name, \
            (SELECT count(*) FROM pages c WHERE c.trash_root_id = p.id AND c.id <> p.id) \
            + (SELECT count(*) FROM databases c WHERE c.trash_root_id = p.id) AS inside \
         FROM pages p WHERE deleted_at IS NOT NULL AND trash_root_id = id \
         UNION ALL \
         SELECT id, 'database', name, deleted_at, NULL, NULL, 0 FROM databases \
         WHERE deleted_at IS NOT NULL AND trash_root_id = id \
         UNION ALL \
         SELECT r.id, 'row', r.title, r.deleted_at, r.database_id, d.name, 0 FROM rows r \
         JOIN databases d ON d.id = r.database_id \
         WHERE r.deleted_at IS NOT NULL AND r.trash_root_id = r.id \
         ORDER BY deleted_at DESC, id DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| TrashEntry {
            id: row.get("id"),
            kind: match row.get::<&str, _>("kind") {
                "page" => "page",
                "database" => "database",
                _ => "row",
            },
            title: row.get("title"),
            deleted_at: row.get("deleted_at"),
            inside: row.get("inside"),
            database: row
                .get::<Option<Id>, _>("database_id")
                .map(|id| (id, row.get("database_name"))),
        })
        .collect())
}

/// Restores the batch whose root is `id`: everything trashed with it comes back as it was. A
/// root whose parent page is gone or itself trashed comes back at the top level; a row whose
/// database is trashed waits for it.
pub async fn restore_trash(pool: &PgPool, id: Id) -> Result<Restored> {
    let mut tx = write(pool).await?;
    if let Some(row) = sqlx::query(
        "SELECT r.database_id, d.deleted_at IS NOT NULL AS database_trashed FROM rows r \
         JOIN databases d ON d.id = r.database_id \
         WHERE r.id = $1 AND r.trash_root_id = $1 AND r.deleted_at IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    {
        if row.get::<bool, _>("database_trashed") {
            return Ok(Restored::Blocked(
                "Its database is in the trash: restore the database first.".to_owned(),
            ));
        }
        sqlx::query("UPDATE rows SET deleted_at = NULL, trash_root_id = NULL WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(Restored::Back { top_level: false });
    }
    // A page or database: its parent must be there and not trashed, or it comes back on top.
    let parent: Option<Option<Id>> = sqlx::query_scalar(
        "SELECT parent_id FROM pages WHERE id = $1 AND trash_root_id = $1 \
         UNION ALL SELECT parent_id FROM databases WHERE id = $1 AND trash_root_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(parent) = parent else {
        return Ok(Restored::Missing);
    };
    let parent_there = match parent {
        Some(parent) => {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM pages WHERE id = $1 AND deleted_at IS NULL",
            )
            .bind(parent)
            .fetch_one(&mut *tx)
            .await?
                > 0
        }
        None => true,
    };
    for table in ["pages", "databases"] {
        sqlx::query(&format!(
            "UPDATE {table} SET deleted_at = NULL, trash_root_id = NULL WHERE trash_root_id = $1"
        ))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if !parent_there {
            sqlx::query(&format!(
                "UPDATE {table} SET parent_id = NULL WHERE id = $1"
            ))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(Restored::Back {
        top_level: !parent_there,
    })
}

/// Deletes the batch whose root is `id` for good, with its rows and history. Other trashed
/// things that sat under it keep their own batch, at the top level. `false` when it is not a
/// batch in the trash.
pub async fn purge_trash(pool: &PgPool, id: Id) -> Result<bool> {
    let mut tx = write(pool).await?;
    // A row.
    let row: Option<Id> = sqlx::query_scalar(
        "SELECT database_id FROM rows WHERE id = $1 AND trash_root_id = $1 AND deleted_at IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(database) = row {
        sqlx::query("DELETE FROM versions WHERE node_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM rows WHERE id = $1 AND database_id = $2")
            .bind(id)
            .bind(database)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(true);
    }
    let pages: Vec<Id> = sqlx::query_scalar("SELECT id FROM pages WHERE trash_root_id = $1")
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
    let databases: Vec<Id> =
        sqlx::query_scalar("SELECT id FROM databases WHERE trash_root_id = $1")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
    if !pages.contains(&id) && !databases.contains(&id) {
        return Ok(false);
    }
    // What sat under it but was trashed on its own keeps its batch, detached.
    for table in ["pages", "databases"] {
        sqlx::query(&format!(
            "UPDATE {table} SET parent_id = NULL WHERE parent_id = ANY($1) \
             AND (trash_root_id IS NULL OR trash_root_id <> $2)"
        ))
        .bind(&pages)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    // Relations elsewhere that pair with a purged database's become one-way; their links to
    // its rows go with the rows.
    let all = properties_by_database(&mut *tx, true).await?;
    let gone: Vec<Id> = databases
        .iter()
        .flat_map(|db| all.get(db).into_iter().flatten().map(|p| p.id))
        .collect();
    for (other, properties) in &all {
        if databases.contains(other) {
            continue;
        }
        for property in properties {
            if let PropertyKind::Relation(config) = &property.kind
                && config
                    .synced_property_id
                    .is_some_and(|id| gone.contains(&id))
            {
                set_kind_in(
                    &mut tx,
                    property.id,
                    &PropertyKind::Relation(config.one_way()),
                )
                .await?;
            }
        }
    }
    sqlx::query(
        "DELETE FROM versions WHERE node_id = ANY($1) \
         OR node_id IN (SELECT id FROM rows WHERE database_id = ANY($2))",
    )
    .bind(&pages)
    .bind(&databases)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM databases WHERE id = ANY($1)")
        .bind(&databases)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM pages WHERE id = ANY($1)")
        .bind(&pages)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
