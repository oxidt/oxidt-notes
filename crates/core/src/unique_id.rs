//! Unique ID properties. A database has at most one. Each row stores its number;
//! the property's `next` is the number the next row gets. Every path that makes rows
//! numbers the rows without one in creation order, in its transaction, and stores `next`. `next`
//! only grows, so a number is never given twice, also after a delete. Clients cannot write
//! numbers; only an import keeps the numbers it brings.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{DatabaseError, Id, Property, PropertyKind};

const MAX_PREFIX_CHARS: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UniqueIdConfig {
    /// Shown before the number, as `PREFIX-12`.
    #[serde(default)]
    pub prefix: Option<String>,
    /// The number of the next row. Only the server changes it.
    #[serde(default = "first")]
    pub next: i64,
}

const fn first() -> i64 {
    1
}

impl Default for UniqueIdConfig {
    fn default() -> Self {
        Self {
            prefix: None,
            next: first(),
        }
    }
}

impl UniqueIdConfig {
    /// A stored or client config; an empty prefix is none.
    pub fn parse(config: &Value) -> Result<Self, String> {
        let mut config: Self =
            serde_json::from_value(config.clone()).map_err(|_| "config".to_owned())?;
        config.prefix = config.prefix.filter(|prefix| !prefix.is_empty());
        if config.prefix.as_ref().is_some_and(|prefix| {
            prefix.chars().count() > MAX_PREFIX_CHARS
                || !prefix
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
        }) {
            return Err("config.prefix".to_owned());
        }
        if config.next < 1 {
            return Err("config.next".to_owned());
        }
        Ok(config)
    }
}

/// `PREFIX-12`, or `12` without a prefix.
pub fn text(kind: &PropertyKind, number: i64) -> String {
    match kind {
        PropertyKind::UniqueId(UniqueIdConfig {
            prefix: Some(prefix),
            ..
        }) => format!("{prefix}-{number}"),
        _ => number.to_string(),
    }
}

/// `kind` as a client set it, with the stored counter of `current`.
pub fn keep_next(current: &PropertyKind, kind: PropertyKind) -> PropertyKind {
    match (current, kind) {
        (PropertyKind::UniqueId(current), PropertyKind::UniqueId(config)) => {
            PropertyKind::UniqueId(UniqueIdConfig {
                next: current.next,
                ..config
            })
        }
        (_, kind) => kind,
    }
}

/// A new property of `kind` (counting from 1), unless the database has a unique ID already.
pub fn fresh(properties: &[Property], kind: PropertyKind) -> Result<PropertyKind, DatabaseError> {
    match kind {
        PropertyKind::UniqueId(config) => {
            if properties
                .iter()
                .any(|property| matches!(property.kind, PropertyKind::UniqueId(_)))
            {
                return Err(DatabaseError::invalid("type"));
            }
            Ok(PropertyKind::UniqueId(UniqueIdConfig {
                next: first(),
                ..config
            }))
        }
        kind => Ok(kind),
    }
}

/// Takes the unique ID numbers out of an import's values; the import keeps them.
pub fn take_imported(properties: &[Property], values: &mut Vec<(Id, Value)>) -> Vec<(Id, i64)> {
    let mut numbers = Vec::new();
    values.retain(|(property_id, raw)| {
        let unique = properties.iter().any(|property| {
            property.id == *property_id && matches!(property.kind, PropertyKind::UniqueId(_))
        });
        if unique && let Some(number) = raw.as_i64().filter(|number| *number > 0) {
            numbers.push((*property_id, number));
        }
        !unique
    });
    numbers
}
