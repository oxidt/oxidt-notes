//! Relation properties: links from rows of one database to rows of a target database (or the
//! same one). A relation cell's value is the list of linked row ids. In a two-way pair, the
//! links belong to the `primary` property; the synced property in the target database shows the
//! same links from the other side, so the app stores each link once.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::computed::RelatedPage;
use crate::rollups::RollupConfig;
use crate::{Id, MAX_CELL_ITEMS, Property, PropertyKind};

/// Links one relation cell may hold for a write, on either side.
pub const MAX_LINKS: usize = MAX_CELL_ITEMS;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationLimit {
    #[default]
    None,
    One,
}

/// The config of a relation property. Stored as `{database_id, limit, synced_property_id,
/// primary}`; a client sends `{database_id, limit, two_way}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationConfig {
    /// The target database.
    pub database_id: Id,
    #[serde(default)]
    pub limit: RelationLimit,
    /// The other property of a two-way pair, in the target database.
    #[serde(default)]
    pub synced_property_id: Option<Id>,
    /// The links of the pair are stored under this property (a one-way relation is primary).
    #[serde(default = "primary")]
    pub primary: bool,
    /// Input only: "Show on `<target database>`". Absent keeps the pairing as it is.
    #[serde(default, skip_serializing)]
    pub two_way: Option<bool>,
}

const fn primary() -> bool {
    true
}

impl RelationConfig {
    fn stored(&self) -> Self {
        Self {
            two_way: None,
            ..self.clone()
        }
    }

    /// The config once the other side of its pair is gone: a one-way relation that keeps its
    /// target and limit. The app moves the pair's links to it first when it was not primary.
    #[must_use]
    pub fn one_way(&self) -> Self {
        Self {
            synced_property_id: None,
            primary: true,
            ..self.stored()
        }
    }

    /// The config of the synced property that "also show on the other database" adds to the
    /// target: it points back at `database_id`, pairs with `property_id`, and reads the links
    /// stored under that primary property. It links any number of rows.
    #[must_use]
    pub fn synced(database_id: Id, property_id: Id) -> Self {
        Self {
            database_id,
            limit: RelationLimit::None,
            synced_property_id: Some(property_id),
            primary: false,
            two_way: None,
        }
    }
}

/// The name of the synced property of a two-way pair: the name of the database it points
/// back to, or, for a relation within one database, the property's name with "(other side)".
#[must_use]
pub fn synced_name(database: &str, property: &str, same_database: bool) -> String {
    let name = if same_database {
        format!("{property} (other side)")
    } else if database.trim().is_empty() {
        "Untitled".to_owned()
    } else {
        database.trim().to_owned()
    };
    name.chars().take(crate::MAX_NAME_CHARS).collect()
}

/// Parses a relation value: page ids, unique, at most 100 (one with `limit: one`). `[]` and
/// `null` are empty.
pub fn parse_ids(config: &RelationConfig, raw: &Value) -> Result<Option<Vec<Id>>, ()> {
    let list = match raw {
        Value::Null => return Ok(None),
        Value::Array(list) => list,
        _ => return Err(()),
    };
    let max = match config.limit {
        RelationLimit::One => 1,
        RelationLimit::None => MAX_LINKS,
    };
    if list.len() > max {
        return Err(());
    }
    let mut ids = Vec::with_capacity(list.len());
    for item in list {
        let id: Id = item.as_str().ok_or(())?.parse().map_err(|_| ())?;
        if ids.contains(&id) {
            return Err(());
        }
        ids.push(id);
    }
    Ok((!ids.is_empty()).then_some(ids))
}

/// The links a relation cell holds after a form edit: the `current` links, plus the ids the
/// form added and minus the ids it removed, both measured against what it showed (`shown`).
/// `None` when the form changed nothing, so an unchanged field never writes or fails: a
/// row form that shows both sides of a pair, or a side with more links than one write may
/// set, saves the other fields as they are.
#[must_use]
pub fn edited(shown: &[Id], submitted: &[Id], current: &[Id]) -> Option<Vec<Id>> {
    let added: Vec<Id> = submitted
        .iter()
        .filter(|id| !shown.contains(id))
        .copied()
        .collect();
    let removed: Vec<&Id> = shown.iter().filter(|id| !submitted.contains(id)).collect();
    if added.is_empty() && removed.is_empty() {
        return None;
    }
    let mut links: Vec<Id> = current
        .iter()
        .filter(|id| !removed.contains(id))
        .copied()
        .collect();
    for id in added {
        if !links.contains(&id) {
            links.push(id);
        }
    }
    Some(links)
}

/// What a relation or rollup has lost, when it can no longer show anything.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lost {
    /// The database it links to (or its relation links to) was deleted.
    Database,
    /// A rollup's relation was deleted.
    Relation,
    /// The property a rollup reads was deleted.
    Property,
}

/// What `property` (a relation or rollup among `properties`) has lost, if anything.
/// `targets` gives a database's properties, `None` for a database that is gone.
pub fn lost(
    property: &Property,
    properties: &[Property],
    targets: impl Fn(Id) -> Option<Vec<Property>>,
) -> Option<Lost> {
    match &property.kind {
        PropertyKind::Relation(config) => targets(config.database_id)
            .is_none()
            .then_some(Lost::Database),
        PropertyKind::Rollup(config) => {
            let Some(PropertyKind::Relation(relation)) = properties
                .iter()
                .find(|p| p.id == config.relation_property_id)
                .map(|p| &p.kind)
            else {
                return Some(Lost::Relation);
            };
            let Some(target) = targets(relation.database_id) else {
                return Some(Lost::Database);
            };
            (!target.iter().any(|p| p.id == config.target_property_id)).then_some(Lost::Property)
        }
        _ => None,
    }
}

/// The kind of a copied property in a duplicated database: relations keep their target and
/// become one-way, rollups follow the copied relation.
pub fn copied_kind(kind: &PropertyKind, ids: &HashMap<Id, Id>) -> PropertyKind {
    match kind {
        PropertyKind::Relation(config) => PropertyKind::Relation(RelationConfig {
            synced_property_id: None,
            primary: true,
            ..config.stored()
        }),
        PropertyKind::Rollup(config) => PropertyKind::Rollup(RollupConfig {
            relation_property_id: ids
                .get(&config.relation_property_id)
                .copied()
                .unwrap_or(config.relation_property_id),
            ..config.clone()
        }),
        other => other.clone(),
    }
}

/// The titles of related pages of one relation cell, for exports: visible pages only.
pub fn titles(value: Option<&Value>, related: &BTreeMap<String, RelatedPage>) -> String {
    value
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .filter_map(|id| related.get(id))
                .map(|page| page.title.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{parse_value, value_from_form};

    fn config(limit: RelationLimit) -> RelationConfig {
        RelationConfig {
            database_id: Id::nil(),
            limit,
            synced_property_id: None,
            primary: true,
            two_way: None,
        }
    }

    #[test]
    fn form_values_become_link_ids_within_the_limit() {
        let (a, b) = (Id::now_v7().to_string(), Id::now_v7().to_string());
        let kind = PropertyKind::Relation(config(RelationLimit::None));
        let raw = value_from_form(&kind, &[&a, &b]);
        assert_eq!(
            parse_ids(&config(RelationLimit::None), &raw)
                .unwrap()
                .unwrap()
                .len(),
            2
        );
        assert!(parse_ids(&config(RelationLimit::One), &raw).is_err());
        assert_eq!(
            parse_ids(&config(RelationLimit::One), &value_from_form(&kind, &[])),
            Ok(None)
        );
        assert!(parse_ids(&config(RelationLimit::None), &json!([a, a])).is_err());
        assert!(parse_ids(&config(RelationLimit::None), &json!(["nope"])).is_err());
        // `parse_value` checks a relation the same way.
        assert!(parse_value(&kind, &json!([b, b])).is_err());
        assert_eq!(
            crate::refusal(
                &PropertyKind::Relation(config(RelationLimit::One)),
                &json!([a, b])
            ),
            "Link one row at most."
        );
    }

    #[test]
    fn a_relation_or_rollup_says_what_it_lost() {
        let target = Id::now_v7();
        let property = |name: &str, kind: PropertyKind| Property {
            id: Id::now_v7(),
            name: name.to_owned(),
            kind,
            position: 0,
        };
        let credits = property("Credits", PropertyKind::Text);
        let link = property(
            "Course",
            PropertyKind::Relation(config(RelationLimit::None)),
        );
        let link = Property {
            kind: PropertyKind::Relation(RelationConfig {
                database_id: target,
                ..config(RelationLimit::None)
            }),
            ..link
        };
        let rollup = |relation: Id, read: Id| {
            property(
                "Sum",
                PropertyKind::Rollup(crate::RollupConfig {
                    relation_property_id: relation,
                    target_property_id: read,
                    function: crate::RollupFunction::CountAll,
                }),
            )
        };
        let properties = vec![link.clone()];
        let alive = |db: Id| (db == target).then(|| vec![credits.clone()]);
        let gone = |_: Id| None;
        assert_eq!(lost(&link, &properties, alive), None);
        assert_eq!(lost(&link, &properties, gone), Some(Lost::Database));
        assert_eq!(lost(&rollup(link.id, credits.id), &properties, alive), None);
        assert_eq!(
            lost(&rollup(link.id, Id::now_v7()), &properties, alive),
            Some(Lost::Property)
        );
        assert_eq!(
            lost(&rollup(Id::now_v7(), credits.id), &properties, alive),
            Some(Lost::Relation)
        );
        assert_eq!(
            lost(&rollup(link.id, credits.id), &properties, gone),
            Some(Lost::Database)
        );
    }

    #[test]
    fn a_form_edit_applies_only_what_it_changed() {
        let [a, b, c, d] = [0, 1, 2, 3].map(|_| Id::now_v7());
        // Nothing changed: nothing to write, whatever the cell holds now.
        assert_eq!(edited(&[a, b], &[b, a], &[a, b, c]), None);
        // Added c and removed a, while d was linked from the other side meanwhile.
        assert_eq!(edited(&[a, b], &[b, c], &[a, b, d]), Some(vec![b, d, c]));
        // A self-link the other field of the same form just added stays.
        assert_eq!(edited(&[], &[], &[a]), None);
        assert_eq!(edited(&[], &[b], &[a]), Some(vec![a, b]));
    }

    #[test]
    fn a_pair_turns_one_way_and_names_its_other_side() {
        let (db, property) = (Id::now_v7(), Id::now_v7());
        let synced = RelationConfig::synced(db, property);
        assert!(!synced.primary);
        assert_eq!(synced.synced_property_id, Some(property));
        let alone = synced.one_way();
        assert!(alone.primary && alone.synced_property_id.is_none());
        assert_eq!(alone.database_id, db);
        assert_eq!(synced_name("Subjects", "Subject", false), "Subjects");
        assert_eq!(synced_name(" ", "Subject", false), "Untitled");
        assert_eq!(
            synced_name("Tasks", "Blocked by", true),
            "Blocked by (other side)"
        );
    }
}
