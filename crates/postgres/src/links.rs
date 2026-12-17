//! Relation writes: a relation cell, and the relation fields of a row form. Each checks with
//! oxidt-notes-core and writes through `store`, which takes the pair's lock and checks that
//! the row and property belong to the database named.

use oxidt_notes_core::{
    Id, Property, PropertyKind, form::row_form, refusal, relations, value_from_form,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};

use crate::{
    keys::{Created, Key, claim},
    store::{self, Result},
};

/// What a relation write came to.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Saved,
    /// The value was refused; the reason, for people.
    Refused(String),
    /// The row or property is not in the database named.
    NotFound,
    /// The row changed since the revision the form was read at; nothing was written.
    Stale,
}

/// One relation cell from its form values: the linked row ids, which replace the cell's.
pub async fn save_cell(
    pool: &PgPool,
    database: Id,
    row: Id,
    property: &Property,
    values: &[&str],
) -> Result<Outcome> {
    let PropertyKind::Relation(config) = &property.kind else {
        return Ok(Outcome::NotFound);
    };
    let raw = value_from_form(&property.kind, values);
    let Ok(ids) = relations::parse_ids(config, &raw) else {
        return Ok(Outcome::Refused(refusal(&property.kind, &raw)));
    };
    let written =
        store::set_links(pool, database, row, property.id, &ids.unwrap_or_default()).await?;
    Ok(if written {
        Outcome::Saved
    } else {
        Outcome::NotFound
    })
}

/// The relation fields of a row form (`fields` as submitted), inside `tx`. Each field writes only what
/// it changed against what the form showed (`relations::edited`), so an unchanged field
/// never writes or fails, and the two sides of a same-database pair in one form do not
/// undo each other. The limit applies to the links a changed field leaves.
pub async fn save_row(
    tx: &mut PgConnection,
    database: Id,
    row: Id,
    properties: &[Property],
    submitted: &[(Id, Vec<Id>)],
) -> Result<Outcome> {
    let owned = sqlx::query("SELECT 1 FROM active_rows WHERE id = $1 AND database_id = $2")
        .bind(row)
        .bind(database)
        .fetch_optional(&mut *tx)
        .await?;
    if owned.is_none() {
        return Ok(Outcome::NotFound);
    }
    let relations: Vec<(&Property, &Vec<Id>)> = submitted
        .iter()
        .filter_map(|(id, ids)| Some((properties.iter().find(|p| p.id == *id)?, ids)))
        .collect();
    // What the form showed: the links before this save.
    let mut shown = Vec::new();
    for (property, _) in &relations {
        shown.push(store::row_links(&mut *tx, property, row).await?);
    }
    for ((property, submitted), shown) in relations.into_iter().zip(shown) {
        let PropertyKind::Relation(config) = &property.kind else {
            continue;
        };
        let current = store::row_links(&mut *tx, property, row).await?;
        let Some(links) = relations::edited(&shown, submitted, &current) else {
            continue;
        };
        let raw = Value::Array(links.iter().map(|id| json!(id)).collect());
        if relations::parse_ids(config, &raw).is_err() {
            let message = refusal(&property.kind, &raw);
            return Ok(Outcome::Refused(format!("{}: {message}", property.name)));
        }
        if !store::set_links_in(tx, database, row, property.id, &links).await? {
            return Ok(Outcome::NotFound);
        }
    }
    Ok(Outcome::Saved)
}

/// A row's whole form: its title, every field and the relation fields, in one transaction:
/// a refusal (which names the property and its reason) changes nothing. With `expected`, the
/// row must still be at that revision, or nothing is written ([`Outcome::Stale`]).
pub async fn save_row_form(
    pool: &PgPool,
    database: Id,
    row: Id,
    properties: &[Property],
    fields: &[(String, String)],
    expected: Option<i64>,
    style: &oxidt_notes_core::numbers::NumberStyle,
) -> Result<Outcome> {
    let form = match row_form(properties, fields, style) {
        Ok(form) => form,
        Err(message) => return Ok(Outcome::Refused(message)),
    };
    let mut tx = store::write(pool).await?;
    match store::save_row_in(&mut tx, database, row, &form.title, &form.values, expected).await? {
        store::Written::Saved => {}
        store::Written::Stale => return Ok(Outcome::Stale),
        store::Written::Missing => return Ok(Outcome::NotFound),
        store::Written::Refused(why) => return Ok(Outcome::Refused(why)),
    }
    let outcome = save_row(&mut tx, database, row, properties, &form.relations).await?;
    if outcome == Outcome::Saved {
        tx.commit().await?;
    }
    Ok(outcome)
}

/// A new row from its whole form, in one transaction: a refusal leaves nothing behind. Safe
/// to send again with a key.
pub async fn create_row(
    pool: &PgPool,
    database: Id,
    properties: &[Property],
    fields: &[(String, String)],
    style: &oxidt_notes_core::numbers::NumberStyle,
    key: Option<Key<'_>>,
) -> Result<Created> {
    let form = match row_form(properties, fields, style) {
        Ok(form) => form,
        Err(message) => return Ok(Created::Refused(message)),
    };
    let mut tx = store::write(pool).await?;
    let created = claim(&mut tx, key, Id::now_v7()).await?;
    let Created::New(id) = created else {
        return Ok(created);
    };
    let gone = || Created::Refused("No such database.".to_owned());
    let there = sqlx::query("SELECT 1 FROM databases WHERE id = $1 AND deleted_at IS NULL")
        .bind(database)
        .fetch_optional(&mut *tx)
        .await?;
    if there.is_none() {
        return Ok(gone());
    }
    store::add_row_in(&mut tx, database, id, &form.title).await?;
    store::save_row_in(&mut tx, database, id, &form.title, &form.values, None).await?;
    match save_row(&mut tx, database, id, properties, &form.relations).await? {
        Outcome::Saved => {}
        Outcome::Refused(message) => return Ok(Created::Refused(message)),
        Outcome::NotFound | Outcome::Stale => return Ok(gone()),
    }
    tx.commit().await?;
    Ok(created)
}
