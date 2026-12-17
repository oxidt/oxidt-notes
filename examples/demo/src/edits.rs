//! Property edits that touch more than the property's own row, each in one transaction:
//! a new config (formulas that read the property get their new result type, views are
//! repaired), an option deleted with the values that used it, a change of type with every
//! value converted, a relation's limit and its other side. Core decides; this is SQL.

use oxidt_notes_core::{
    CellValue, Id, Property, PropertyKind, PropertyType, RelationConfig, RelationLimit, convert,
    edit::{self, without_option},
    parse_value, property_form, relations,
};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row};

use crate::store::{self, Result};

/// What an edit came to.
#[derive(Debug, PartialEq)]
pub enum Edited {
    Saved,
    /// Refused, with the reason for people.
    Refused(String),
    /// The property is not in the database named.
    NotFound,
}

/// The property of `database`, locked for the rest of `tx`; `None` when it is missing or
/// cannot be read (see `store::properties_read`).
async fn lock_property(tx: &mut PgConnection, database: Id, id: Id) -> Result<Option<Property>> {
    let row = sqlx::query(
        "SELECT id, name, type, config, position FROM properties \
         WHERE id = $1 AND database_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(database)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(row.and_then(|row| {
        Property::from_stored(
            &row.get::<Id, _>("id").to_string(),
            row.get("name"),
            row.get("type"),
            &row.get::<Value, _>("config").to_string(),
            row.get("position"),
        )
        .ok()
    }))
}

async fn write_kind(tx: &mut PgConnection, id: Id, kind: &PropertyKind) -> Result<()> {
    sqlx::query("UPDATE properties SET type = $2, config = $3 WHERE id = $1")
        .bind(id)
        .bind(kind.property_type().as_str())
        .bind(kind.config_json())
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// After a property changed: writes what `property_form::settle` found (formulas retyped,
/// views repaired). A view whose settings cannot be read keeps them until it is itself
/// changed.
async fn settle(tx: &mut PgConnection, database: Id) -> Result<()> {
    let properties = store::properties(&mut *tx, database).await?;
    let (views, unreadable) = store::views_read(&mut *tx, database).await?;
    let views: Vec<_> = views
        .into_iter()
        .filter(|view| !unreadable.contains_key(&view.id))
        .collect();
    let settled = property_form::settle(&properties, &views);
    for (id, kind) in &settled.retyped {
        write_kind(tx, *id, kind).await?;
    }
    for (id, config) in &settled.views {
        store::save_view_in(&mut *tx, database, *id, config).await?;
    }
    Ok(())
}

/// Replaces the config of a property of `database` with `kind` (same type), which core has
/// checked.
pub async fn set_config(
    pool: &PgPool,
    database: Id,
    id: Id,
    kind: &PropertyKind,
) -> Result<Edited> {
    let mut tx = store::write(pool).await?;
    let Some(property) = lock_property(&mut tx, database, id).await? else {
        return Ok(Edited::NotFound);
    };
    if property.kind.property_type() != kind.property_type() {
        return Ok(Edited::Refused(
            "The property changed meanwhile.".to_owned(),
        ));
    }
    write_kind(&mut tx, id, kind).await?;
    settle(&mut tx, database).await?;
    tx.commit().await?;
    Ok(Edited::Saved)
}

/// Applies one option change; a deleted option's values are cleared (a multi-select keeps
/// its other options). Returns how it went and how many rows changed.
pub async fn edit_options(
    pool: &PgPool,
    database: Id,
    id: Id,
    change: edit::OptionEdit,
) -> Result<(Edited, usize)> {
    let mut tx = store::write(pool).await?;
    let Some(property) = lock_property(&mut tx, database, id).await? else {
        return Ok((Edited::NotFound, 0));
    };
    let deleted = match &change {
        edit::OptionEdit::Delete { id } => Some(id.clone()),
        _ => None,
    };
    let kind = match edit::edit_options(&property.kind, change) {
        Ok(kind) => kind,
        Err(message) => return Ok((Edited::Refused(message), 0)),
    };
    let mut cleared = 0;
    if let Some(option) = deleted {
        let values = sqlx::query("SELECT row_id, value FROM row_values WHERE property_id = $1")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
        for row in &values {
            let Some(next) = without_option(&row.get::<Value, _>("value"), &option) else {
                continue;
            };
            cleared += 1;
            let row_id: Id = row.get("row_id");
            match next {
                Some(value) => {
                    sqlx::query(
                        "UPDATE row_values SET value = $3 WHERE row_id = $1 AND property_id = $2",
                    )
                    .bind(row_id)
                    .bind(id)
                    .bind(value)
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query("DELETE FROM row_values WHERE row_id = $1 AND property_id = $2")
                        .bind(row_id)
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
    }
    write_kind(&mut tx, id, &kind).await?;
    settle(&mut tx, database).await?;
    tx.commit().await?;
    Ok((Edited::Saved, cleared))
}

/// The values of a property as core reads them, by row: values that no longer fit are left
/// out (they read as empty).
async fn values_of(tx: &mut PgConnection, property: &Property) -> Result<Vec<(String, CellValue)>> {
    let rows = sqlx::query("SELECT row_id, value FROM row_values WHERE property_id = $1")
        .bind(property.id)
        .fetch_all(&mut *tx)
        .await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let value = parse_value(&property.kind, &row.get::<Value, _>("value"))
                .ok()
                .flatten()?;
            Some((row.get::<Id, _>("row_id").to_string(), value))
        })
        .collect())
}

/// A type change's dry run: `(converted, cleared)`, or `None` when the property is not in
/// `database` or cannot change to `to`.
pub async fn type_change_counts(
    pool: &PgPool,
    database: Id,
    id: Id,
    to: PropertyType,
) -> Result<Option<(Property, usize, usize)>> {
    let mut tx = store::write(pool).await?;
    let Some(property) = lock_property(&mut tx, database, id).await? else {
        return Ok(None);
    };
    if !edit::type_changes(&property.kind).contains(&to) {
        return Ok(None);
    }
    let values = values_of(&mut tx, &property).await?;
    let (converted, cleared) = convert(&property.kind, to, values).counts();
    tx.rollback().await?;
    Ok(Some((property, converted, cleared)))
}

/// Changes a property's type: every value converted (or cleared) as `convert` says, the new
/// type and config stored, formulas retyped and views repaired, all at once.
pub async fn change_type(pool: &PgPool, database: Id, id: Id, to: PropertyType) -> Result<Edited> {
    let mut tx = store::write(pool).await?;
    let Some(property) = lock_property(&mut tx, database, id).await? else {
        return Ok(Edited::NotFound);
    };
    if !edit::type_changes(&property.kind).contains(&to) {
        return Ok(Edited::Refused(
            "This property cannot change to that type.".to_owned(),
        ));
    }
    let values = values_of(&mut tx, &property).await?;
    let conversion = convert(&property.kind, to, values);
    // Values that did not parse under the old type read as empty, and stay so.
    sqlx::query("DELETE FROM row_values WHERE property_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (row, value) in &conversion.values {
        let Some(value) = value else { continue };
        sqlx::query("INSERT INTO row_values (row_id, property_id, value) VALUES ($1, $2, $3)")
            .bind(row.parse::<Id>().map_err(|_| store::corrupt("row id"))?)
            .bind(id)
            .bind(value.to_json())
            .execute(&mut *tx)
            .await?;
    }
    write_kind(&mut tx, id, &conversion.kind).await?;
    settle(&mut tx, database).await?;
    tx.commit().await?;
    Ok(Edited::Saved)
}

/// A relation's limit and its other side, under the pair's lock: `limit` through
/// `edit::limit_change` (refused while a cell links more than one row), and `two_way` adds
/// the other side (named by `relations::synced_name`) or deletes it, leaving the links.
pub async fn set_relation(
    pool: &PgPool,
    database: Id,
    id: Id,
    limit: RelationLimit,
    two_way: bool,
) -> Result<Edited> {
    let mut tx = store::write(pool).await?;
    let Some(config) = store::relation_in(&mut tx, database, id).await? else {
        return Ok(Edited::NotFound);
    };
    store::lock_pair(&mut tx, database, config.database_id).await?;
    let Some(config) = store::relation_in(&mut tx, database, id).await? else {
        return Ok(Edited::NotFound);
    };
    let most: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(n), 0) FROM \
         (SELECT count(*) AS n FROM links WHERE property_id = $1 GROUP BY row_id) counts",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let config = match edit::limit_change(&config, limit, usize::try_from(most).unwrap_or(0)) {
        Ok(config) => config,
        Err(message) => return Ok(Edited::Refused(message)),
    };
    let target_exists = sqlx::query("SELECT 1 FROM databases WHERE id = $1 AND deleted_at IS NULL")
        .bind(config.database_id)
        .fetch_optional(&mut *tx)
        .await?
        .is_some();
    let config = match (config.synced_property_id, two_way) {
        (None, true) if target_exists => {
            let name: String = sqlx::query_scalar("SELECT name FROM databases WHERE id = $1")
                .bind(database)
                .fetch_one(&mut *tx)
                .await?;
            let own: String = sqlx::query_scalar("SELECT name FROM properties WHERE id = $1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            let synced_name = relations::synced_name(&name, &own, config.database_id == database);
            let synced = PropertyKind::Relation(RelationConfig::synced(database, id));
            let synced_id = Id::now_v7();
            sqlx::query(
                "INSERT INTO properties (id, database_id, name, type, config, position) \
                 VALUES ($1, $2, $3, 'relation', $4, \
                    (SELECT COALESCE(MAX(position), 0) + 1 FROM properties WHERE database_id = $2))",
            )
            .bind(synced_id)
            .bind(config.database_id)
            .bind(&synced_name)
            .bind(synced.config_json())
            .execute(&mut *tx)
            .await?;
            RelationConfig {
                synced_property_id: Some(synced_id),
                ..config.one_way()
            }
        }
        (Some(other), false) => {
            // The other side goes; the links are stored under this one and stay.
            sqlx::query("DELETE FROM properties WHERE id = $1 AND database_id = $2")
                .bind(other)
                .bind(config.database_id)
                .execute(&mut *tx)
                .await?;
            config.one_way()
        }
        _ => config,
    };
    write_kind(&mut tx, id, &PropertyKind::Relation(config)).await?;
    tx.commit().await?;
    Ok(Edited::Saved)
}
