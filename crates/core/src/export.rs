//! Rows as plain text, for exports and search.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use crate::{
    CellValue, DatabaseRow, DatabaseView, Id, NumberFormats, Property, PropertyKind, RelatedPage,
    StatusGroup, TimestampMillis, ViewType, display_text, parse_value,
};
use crate::{relations, rollups};

/// A row to export: its stored values parsed, its computed cells as text.
#[derive(Clone, Debug)]
pub struct ExportRow {
    pub id: Id,
    pub title: String,
    pub created_at: TimestampMillis,
    pub created_by: Id,
    pub updated_at: TimestampMillis,
    pub updated_by: Id,
    pub values: HashMap<Id, CellValue>,
    /// Display text of computed cells (relations: titles the reader can read; rollups).
    pub computed: HashMap<Id, String>,
}

impl ExportRow {
    /// `row` after [`crate::compute`], with `related_pages` of the same read and the rollups'
    /// number formats (`rollups::number_formats`), so a sum of hours exports as `16 h`.
    #[must_use]
    pub fn new(
        properties: &[Property],
        row: &DatabaseRow,
        related_pages: &BTreeMap<String, RelatedPage>,
        number_formats: &NumberFormats,
    ) -> Self {
        Self {
            id: row.id,
            title: row.title.clone(),
            created_at: row.created_at,
            created_by: row.created_by,
            updated_at: row.updated_at,
            updated_by: row.updated_by,
            values: stored(properties, &row.values),
            computed: computed_text(properties, &row.values, related_pages, number_formats),
        }
    }
}

/// The properties a view shows, in order: a table's visible columns (properties the config
/// does not name yet come last), a board's, a list's, a calendar's or a gallery's title and
/// card properties.
#[must_use]
pub fn view_properties<'a>(properties: &'a [Property], view: &DatabaseView) -> Vec<&'a Property> {
    let by_id: HashMap<Id, &Property> = properties
        .iter()
        .map(|property| (property.id, property))
        .collect();
    if matches!(
        view.view_type,
        ViewType::Board | ViewType::List | ViewType::Calendar | ViewType::Gallery
    ) {
        let title = properties
            .iter()
            .find(|property| property.kind == PropertyKind::Title);
        return title
            .into_iter()
            .chain(
                view.config
                    .card_properties
                    .iter()
                    .filter_map(|id| by_id.get(id).copied()),
            )
            .collect();
    }
    let named: HashSet<Id> = view
        .config
        .columns
        .iter()
        .map(|column| column.property_id)
        .collect();
    view.config
        .columns
        .iter()
        .filter(|column| !column.hidden)
        .filter_map(|column| by_id.get(&column.property_id).copied())
        .chain(
            properties
                .iter()
                .filter(|property| !named.contains(&property.id)),
        )
        .collect()
}

/// A value as an export writes it : the display text in a fixed format for machines.
/// Numbers as stored, dates as ISO 8601 (`start/end` for a range), option and member names joined
/// with ", ", a checkbox as `true` or `false`; a status without a value is its first `todo`
/// option, and the computed properties read the row's page.
#[must_use]
pub fn cell_text(property: &Property, row: &ExportRow, members: &HashMap<Id, String>) -> String {
    let names = |ids: &[Id]| {
        ids.iter()
            .filter_map(|id| members.get(id).map(String::as_str))
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    match &property.kind {
        PropertyKind::Title => return row.title.clone(),
        PropertyKind::Relation(_) | PropertyKind::Rollup(_) => {
            return row.computed.get(&property.id).cloned().unwrap_or_default();
        }
        PropertyKind::CreatedTime(_) => return row.created_at.to_string(),
        PropertyKind::LastEditedTime(_) => return row.updated_at.to_string(),
        PropertyKind::CreatedBy => return names(&[row.created_by]),
        PropertyKind::LastEditedBy => return names(&[row.updated_by]),
        PropertyKind::Checkbox => {
            return if row.values.contains_key(&property.id) {
                "true".to_owned()
            } else {
                "false".to_owned()
            };
        }
        _ => {}
    }
    match (row.values.get(&property.id), &property.kind) {
        (Some(CellValue::People(ids)), _) => names(ids),
        (Some(value), kind) => display_text(kind, value),
        (None, PropertyKind::Status(options)) => options
            .iter()
            .find(|option| option.group == StatusGroup::Todo)
            .map(|option| option.name.clone())
            .unwrap_or_default(),
        (None, _) => String::new(),
    }
}

/// Whether a property holds numbers (export cells of numbers are never guarded).
#[must_use]
pub fn is_number(property: &Property) -> bool {
    matches!(property.kind, PropertyKind::Number(_))
}

/// The export text of the relation and rollup cells of a row.
fn computed_text(
    properties: &[Property],
    values: &BTreeMap<String, Value>,
    related_pages: &BTreeMap<String, RelatedPage>,
    number_formats: &NumberFormats,
) -> HashMap<Id, String> {
    properties
        .iter()
        .filter_map(|property| {
            let value = values.get(&property.id.to_string());
            let text = match &property.kind {
                PropertyKind::Relation(_) => relations::titles(value, related_pages),
                PropertyKind::Reference(_) => crate::references::titles(value, related_pages),
                PropertyKind::Rollup(config) => {
                    rollups::text(config, value?, number_formats.get(&property.id))
                }
                _ => return None,
            };
            Some((property.id, text))
        })
        .collect()
}

/// Stored values parsed under their properties; values that no longer fit are left out.
fn stored(properties: &[Property], values: &BTreeMap<String, Value>) -> HashMap<Id, CellValue> {
    properties
        .iter()
        .filter_map(|property| {
            let raw = values.get(&property.id.to_string())?;
            let value = parse_value(&property.kind, raw).ok().flatten()?;
            Some((property.id, value))
        })
        .collect()
}
