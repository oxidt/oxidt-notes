//! Values by property name, in the form people type, both ways: what [`read_row`] gives,
//! [`form_fields`] takes back.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::{find_property, option_id, property_key};
use crate::numbers::{edit_text, suffix_hint};
use crate::{
    CellDisplay, CellValue, DatabaseRow, Id, NumberFormats, Property, PropertyKind, RelatedPage,
    UnreadableProperty, cell_display, display_text, parse_value, raw_text,
};

/// Whether an agent can write the property: the kinds a row form has a field for, the title
/// and relations. Formulas, rollups, people, files, unique ids and the created and edited
/// properties are computed or not typed.
#[must_use]
pub const fn writable(kind: &PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Select(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Status(_)
            | PropertyKind::Date(_)
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Relation(_)
            | PropertyKind::Reference(_)
    )
}

/// A number as typed: plain numbers as JSON numbers, numbers with a mark as text with it
/// (`"20%"`, `"16 h"`, `"1234.5 €"`), which [`crate::numbers::parse_text`] reads back.
fn number_text(number: f64, kind: &PropertyKind) -> Value {
    let PropertyKind::Number(config) = kind else {
        return json!(number);
    };
    let text = edit_text(number, config);
    match suffix_hint(config) {
        Some(mark) if mark == "%" => json!(format!("{text}%")),
        Some(mark) => json!(format!("{text} {mark}")),
        None => text
            .parse::<f64>()
            .map_or_else(|_| json!(text), |n| json!(n)),
    }
}

/// One cell as an agent reads it, in the form it writes: option names, a number with its
/// mark, a date or `start/end` range, linked rows as `{id, title}`. A stored value that does
/// not fit its property is `{"invalid": raw}`; computed cells read as shown, a computed
/// number as a plain number.
#[must_use]
pub fn read_value(
    property: &Property,
    row: &DatabaseRow,
    related_pages: &BTreeMap<String, RelatedPage>,
    number_formats: &NumberFormats,
) -> Value {
    let raw = row.values.get(&property.id.to_string());
    match &property.kind {
        PropertyKind::Title => return json!(row.title),
        // What the reader may see, by the app's key and title; the rest reads as missing.
        PropertyKind::Reference(_) => {
            let targets: Vec<Value> = raw
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|id| {
                    related_pages
                        .get(id)
                        .map(|target| json!({ "id": id, "key": target.key, "title": target.title }))
                })
                .collect();
            return json!(targets);
        }
        PropertyKind::Relation(_) => {
            let links: Vec<Value> = raw
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|id| {
                    related_pages
                        .get(id)
                        .map(|page| json!({ "id": id, "title": page.title }))
                })
                .collect();
            return json!(links);
        }
        // Times and computed dates stay machine-readable for an agent (RFC 3339, a range as
        // `start/end`); people see them in the database's date format.
        PropertyKind::CreatedTime(_) => return json!(row.created_at.to_string()),
        PropertyKind::LastEditedTime(_) => return json!(row.updated_at.to_string()),
        PropertyKind::Rollup(config) if raw.is_some_and(|raw| !raw.is_number()) => {
            let text = crate::rollups::text(config, raw.unwrap_or(&Value::Null), None);
            return if text.is_empty() {
                Value::Null
            } else {
                json!(text)
            };
        }
        PropertyKind::Formula(_) if raw.is_some_and(|raw| raw.get("start").is_some()) => {
            let raw = raw.unwrap_or(&Value::Null);
            let start = raw.get("start").and_then(Value::as_str).unwrap_or_default();
            return match raw.get("end").and_then(Value::as_str) {
                Some(end) => json!(format!("{start}/{end}")),
                None => json!(start),
            };
        }
        kind if !writable(kind) => {
            // A computed number stays a number, for arithmetic; its format is in describe.
            if let Some(number) = raw.filter(|raw| raw.is_number()) {
                return number.clone();
            }
            let shown = cell_display(
                property,
                row,
                &Default::default(),
                related_pages,
                number_formats,
            );
            return match shown {
                CellDisplay::Empty => Value::Null,
                CellDisplay::Checkbox(ticked) => json!(ticked),
                CellDisplay::Error(message) => json!({ "error": message }),
                CellDisplay::Invalid(raw) => json!({ "invalid": raw }),
                CellDisplay::Tags(tags) => {
                    json!(tags.into_iter().map(|tag| tag.name).collect::<Vec<_>>())
                }
                CellDisplay::Link { label, .. } => json!(label),
                CellDisplay::Text(text) | CellDisplay::Number(text) | CellDisplay::Date(text) => {
                    json!(text)
                }
            };
        }
        _ => {}
    }
    let parsed = match raw {
        Some(raw) => match parse_value(&property.kind, raw) {
            Ok(value) => value,
            Err(()) => return json!({ "invalid": raw_text(raw) }),
        },
        None => None,
    };
    match parsed {
        None => match &property.kind {
            PropertyKind::Checkbox => json!(false),
            // An empty status reads as its first "to do" option, as everywhere.
            PropertyKind::Status(_) => {
                match cell_display(
                    property,
                    row,
                    &Default::default(),
                    related_pages,
                    number_formats,
                ) {
                    CellDisplay::Tags(tags) => tags
                        .into_iter()
                        .next()
                        .map_or(Value::Null, |tag| json!(tag.name)),
                    _ => Value::Null,
                }
            }
            _ => Value::Null,
        },
        Some(CellValue::Number(number)) => number_text(number, &property.kind),
        Some(CellValue::Choices(ids)) => json!(
            ids.iter()
                .map(|id| display_text(&property.kind, &CellValue::Choice(id.clone())))
                .collect::<Vec<_>>()
        ),
        Some(CellValue::Date(date)) => json!(match &date.end {
            Some(end) => format!("{}/{}", date.start.as_str(), end.as_str()),
            None => date.start.as_str().to_owned(),
        }),
        Some(CellValue::Checked) => json!(true),
        Some(value) => json!(display_text(&property.kind, &value)),
    }
}

/// A row as an agent reads it: values by property name (id for ambiguous names), `columns`
/// only when given. A property that cannot be read shows its stored value as `{"unreadable": raw}`.
#[must_use]
pub fn read_row(
    properties: &[Property],
    unreadable: &[UnreadableProperty],
    row: &DatabaseRow,
    related_pages: &BTreeMap<String, RelatedPage>,
    number_formats: &NumberFormats,
    columns: Option<&[Id]>,
) -> Map<String, Value> {
    let shown = |id: Id| columns.is_none_or(|columns| columns.contains(&id));
    let ambiguous = super::ambiguous_names(properties, unreadable);
    let mut values = Map::new();
    for property in properties.iter().filter(|p| shown(p.id)) {
        values.insert(
            property_key(&ambiguous, property.id, &property.name),
            read_value(property, row, related_pages, number_formats),
        );
    }
    for property in unreadable.iter().filter(|p| shown(p.id)) {
        if let Some(raw) = row.values.get(&property.id.to_string()) {
            values.insert(
                property_key(&ambiguous, property.id, &property.name),
                json!({ "unreadable": raw_text(raw) }),
            );
        }
    }
    values
}

/// A stored value as the row form's fields would show it, so an unchanged field saves
/// unchanged. A value that does not fit is passed as it is, and refused when saved.
fn current_strings(kind: &PropertyKind, raw: Option<&Value>) -> Vec<String> {
    let Some(raw) = raw.filter(|raw| !raw.is_null()) else {
        return Vec::new();
    };
    if let PropertyKind::Relation(_) | PropertyKind::Reference(_) = kind {
        return raw
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
    }
    match parse_value(kind, raw) {
        Ok(None) => Vec::new(),
        Ok(Some(CellValue::Number(number))) => match kind {
            PropertyKind::Number(config) => vec![edit_text(number, config)],
            _ => vec![number.to_string()],
        },
        Ok(Some(CellValue::Choice(id))) => vec![id],
        Ok(Some(CellValue::Choices(ids))) => ids,
        Ok(Some(CellValue::Date(date))) => std::iter::once(date.start.as_str().to_owned())
            .chain(date.end.map(|end| end.as_str().to_owned()))
            .collect(),
        Ok(Some(CellValue::Checked)) => vec!["on".to_owned()],
        Ok(Some(value)) => vec![display_text(kind, &value)],
        Err(()) => vec![match raw {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }],
    }
}

/// An agent's value for `property` as the row form's strings: option names become ids,
/// relation titles become row ids of `targets` (that database's rows as `(id, title)`).
fn input_strings(
    property: &Property,
    value: &Value,
    targets: &[(Id, String)],
) -> Result<Vec<String>, String> {
    let name = &property.name;
    let scalar = |value: &Value| -> Result<String, String> {
        match value {
            Value::String(text) => Ok(text.clone()),
            Value::Number(number) => Ok(number.to_string()),
            Value::Bool(flag) => Ok(flag.to_string()),
            Value::Object(object) if object.get("id").is_some_and(Value::is_string) => {
                Ok(object["id"].as_str().unwrap_or_default().to_owned())
            }
            _ => Err(format!(
                "{name}: write text, a number, true or false, a list, or null."
            )),
        }
    };
    let option = |value: &Value| -> Result<String, String> {
        let text = scalar(value)?;
        // An unknown name goes through as it is and is refused with the usual reason.
        Ok(option_id(property, &text).unwrap_or(text))
    };
    let items = |value: &Value| -> Vec<Value> {
        match value {
            Value::Array(items) => items.clone(),
            other => vec![other.clone()],
        }
    };
    Ok(match (&property.kind, value) {
        (_, Value::Null) => Vec::new(),
        (PropertyKind::Checkbox, Value::Bool(true)) => vec!["on".to_owned()],
        (PropertyKind::Checkbox, Value::Bool(false)) => Vec::new(),
        (PropertyKind::Checkbox, _) => return Err(format!("{name}: write true or false.")),
        (PropertyKind::Date(_), Value::String(text)) => text.split_once('/').map_or_else(
            || vec![text.clone()],
            |(start, end)| vec![start.to_owned(), end.to_owned()],
        ),
        (PropertyKind::Date(_), Value::Object(object)) => ["start", "end"]
            .into_iter()
            .filter_map(|key| object.get(key).and_then(Value::as_str).map(str::to_owned))
            .collect(),
        (PropertyKind::Select(_) | PropertyKind::Status(_), value) => vec![option(value)?],
        (PropertyKind::MultiSelect(_), value) => {
            items(value).iter().map(option).collect::<Result<_, _>>()?
        }
        (PropertyKind::Relation(_), value) => items(value)
            .iter()
            .map(|item| link(name, &scalar(item)?, targets))
            .collect::<Result<_, _>>()?,
        (_, Value::Array(_)) => return Err(format!("{name}: write one value, not a list.")),
        (_, value) => vec![scalar(value)?],
    })
}

/// A reference cell as the agent writes it: one or a list of the app's keys (`ENG-12`) or ids,
/// each found by the app (`find`, which also checks the reader may see it). `{id}` objects as
/// read back are accepted too.
fn reference_strings(
    name: &str,
    value: &Value,
    find: impl Fn(&str) -> Option<Id>,
) -> Result<Vec<String>, String> {
    let items = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items.clone(),
        other => vec![other.clone()],
    };
    items
        .iter()
        .map(|item| {
            let text = match item {
                Value::String(text) => text.trim().to_owned(),
                Value::Object(object) => object
                    .get("id")
                    .or_else(|| object.get("key"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                _ => return Err(format!("{name}: write a key or an id, or a list of them.")),
            };
            find(&text)
                .map(|id| id.to_string())
                .ok_or_else(|| format!("{name}: nothing called \"{text}\" that you can see."))
        })
        .collect()
}

/// A linked row by id or title among `targets`.
fn link(name: &str, text: &str, targets: &[(Id, String)]) -> Result<String, String> {
    let text = text.trim();
    if let Ok(id) = text.parse::<Id>() {
        return if targets.iter().any(|(row, _)| *row == id) {
            Ok(id.to_string())
        } else {
            Err(format!(
                "{name}: no row with the id {id} in the database it links to."
            ))
        };
    }
    let mut found: Vec<&Id> = targets
        .iter()
        .filter(|(_, title)| title == text)
        .map(|(id, _)| id)
        .collect();
    if found.is_empty() {
        found = targets
            .iter()
            .filter(|(_, title)| title.to_lowercase() == text.to_lowercase())
            .map(|(id, _)| id)
            .collect();
    }
    match found.as_slice() {
        [one] => Ok(one.to_string()),
        [] => Err(format!(
            "{name}: no row titled \"{text}\" in the database it links to."
        )),
        several => Err(format!(
            "{name}: {} rows are titled \"{text}\"; use one of their ids: {}.",
            several.len(),
            several
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The fields of a whole row form (`title`, then `p_{property}` per value) for an agent's
/// `values` by property name: what the row holds now (`current`, none for a new row) with
/// the given values in place. Pass them to the app's row form save, which validates every
/// value and writes all or nothing. `rows_of` gives a database's rows as `(id, title)`, for
/// relation values written as titles. Refused here: an unknown or ambiguous property name, a
/// computed property, a relation title that matches no row or several.
pub fn form_fields(
    properties: &[Property],
    current: Option<&DatabaseRow>,
    values: &Map<String, Value>,
    rows_of: impl Fn(Id) -> Vec<(Id, String)>,
    find_reference: impl Fn(&str, &str) -> Option<Id>,
) -> Result<Vec<(String, String)>, String> {
    let mut title = current.map(|row| row.title.clone()).unwrap_or_default();
    let mut fields: Vec<(Id, Vec<String>)> = properties
        .iter()
        .filter(|p| writable(&p.kind) && p.kind != PropertyKind::Title)
        .map(|p| {
            let raw = current.and_then(|row| row.values.get(&p.id.to_string()));
            (p.id, current_strings(&p.kind, raw))
        })
        .collect();
    for (name, value) in values {
        let property = match find_property(properties, name) {
            Ok(property) => property,
            // The title by its usual name, whatever the property is called.
            Err(_) if name.eq_ignore_ascii_case("title") => properties
                .iter()
                .find(|p| p.kind == PropertyKind::Title)
                .ok_or_else(|| "The database has no title property.".to_owned())?,
            Err(error) => return Err(error),
        };
        if !writable(&property.kind) {
            return Err(format!(
                "{}: it is computed or not typed, so it cannot be written.",
                property.name
            ));
        }
        if property.kind == PropertyKind::Title {
            title = match value {
                Value::Null => String::new(),
                Value::String(text) => text.clone(),
                _ => return Err(format!("{}: write the title as text.", property.name)),
            };
            continue;
        }
        let targets = match &property.kind {
            PropertyKind::Relation(config) => rows_of(config.database_id),
            _ => Vec::new(),
        };
        let strings = match &property.kind {
            PropertyKind::Reference(config) => reference_strings(&property.name, value, |text| {
                find_reference(&config.target, text)
            })?,
            _ => input_strings(property, value, &targets)?,
        };
        if let Some((_, slot)) = fields.iter_mut().find(|(id, _)| *id == property.id) {
            *slot = strings;
        }
    }
    let mut form = vec![("title".to_owned(), title)];
    for (id, strings) in fields {
        form.extend(strings.into_iter().map(|value| (format!("p_{id}"), value)));
    }
    Ok(form)
}
