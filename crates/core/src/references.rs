//! References: a property whose cells point at things the app owns outside its databases
//! (Cadence's issues, the demo's pages), by id. A relation links rows of a database here (its
//! links are stored apart and can pair with a property on the other side); a reference names
//! entities this crate knows nothing of, so its ids are stored as the cell's value, the app
//! resolves them per reader, and there is no other side.
//!
//! The rules follow `[[links]]`: the app puts each target it can show *to this reader* into
//! the `related_pages` map it already passes for relations (title, its key such as `ENG-12`,
//! its address); a target that is missing, trashed or not readable is simply absent and the
//! cell reads as if it were not there. Filters ("contains", "is empty") work on the shown
//! titles, as for relations; a reference does not sort, and rollups do not read references
//! (a rollup reads the properties of rows in a database; a reference's targets have none here).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Id, RelationLimit, relations::MAX_LINKS};

/// The config of a reference property: what it points at (a name the app gives its entities,
/// such as `issue` or `page`), and whether a cell holds one target at most.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceConfig {
    pub target: String,
    #[serde(default)]
    pub limit: RelationLimit,
}

/// The longest target name.
pub const MAX_TARGET_CHARS: usize = 40;

impl ReferenceConfig {
    /// A target name is lowercase letters, digits and `_`, 1 to 40 characters.
    pub fn check(&self) -> Result<(), String> {
        let ok = !self.target.is_empty()
            && self.target.chars().count() <= MAX_TARGET_CHARS
            && self
                .target
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        ok.then_some(()).ok_or_else(|| "config.target".to_owned())
    }

    /// The most targets a cell holds.
    #[must_use]
    pub const fn max(&self) -> usize {
        match self.limit {
            RelationLimit::One => 1,
            RelationLimit::None => MAX_LINKS,
        }
    }
}

/// A reference cell's ids: an array of distinct ids within the limit; `None` when empty.
pub fn parse_ids(config: &ReferenceConfig, raw: &Value) -> Result<Option<Vec<Id>>, ()> {
    let list = match raw {
        Value::Null => return Ok(None),
        Value::Array(list) => list,
        _ => return Err(()),
    };
    if list.len() > config.max() {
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

/// What a target shows: its key and title (`ENG-12 Fix login`), or the title alone.
#[must_use]
pub fn label(target: &crate::RelatedPage) -> String {
    match target.key.as_deref().filter(|key| !key.is_empty()) {
        Some(key) => format!("{key} {}", target.title),
        None => target.title.clone(),
    }
}

/// A reference cell's targets as text, in order, leaving out those the reader cannot see.
#[must_use]
pub fn titles(
    value: Option<&Value>,
    resolved: &std::collections::BTreeMap<String, crate::RelatedPage>,
) -> String {
    value
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .filter_map(|id| resolved.get(id))
                .map(label)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use serde_json::json;

    use super::*;
    use crate::{
        CellDisplay, DatabaseRow, Property, PropertyKind, PropertyType, RelatedPage,
        TimestampMillis, cell_display, parse_value, value_from_form,
    };

    fn reference(limit: RelationLimit) -> Property {
        let kind = PropertyKind::parse(
            PropertyType::Reference,
            Some(&json!({ "target": "issue", "limit": limit })),
        )
        .unwrap();
        Property {
            id: Id::now_v7(),
            name: "Issue".to_owned(),
            kind,
            position: 0,
        }
    }

    #[test]
    fn a_reference_is_configured_by_its_target() {
        let kind = reference(RelationLimit::One).kind;
        assert_eq!(kind.property_type(), PropertyType::Reference);
        assert_eq!(
            kind.config_json(),
            json!({ "target": "issue", "limit": "one" })
        );
        for bad in [
            json!({}),
            json!({ "target": "" }),
            json!({ "target": "Issue" }),
            json!({ "target": "x", "other": 1 }),
        ] {
            assert!(
                PropertyKind::parse(PropertyType::Reference, Some(&bad)).is_err(),
                "{bad}"
            );
        }
        assert!(PropertyKind::parse(PropertyType::Reference, None).is_err());
    }

    #[test]
    fn a_reference_cell_holds_ids_within_its_limit() {
        let (a, b) = (Id::now_v7(), Id::now_v7());
        let one = reference(RelationLimit::One);
        let many = reference(RelationLimit::None);
        assert!(parse_value(&one.kind, &json!([a.to_string()])).is_ok());
        assert!(parse_value(&one.kind, &json!([a.to_string(), b.to_string()])).is_err());
        assert!(parse_value(&many.kind, &json!([a.to_string(), a.to_string()])).is_err());
        assert!(
            parse_value(&many.kind, &json!(["ENG-12"])).is_err(),
            "ids, not keys"
        );
        assert_eq!(parse_value(&many.kind, &json!([])).unwrap(), None);
        // A form posts one field per target.
        let posted = value_from_form(&many.kind, &[&a.to_string(), "", &b.to_string()]);
        assert_eq!(posted, json!([a.to_string(), b.to_string()]));
    }

    #[test]
    fn an_unreadable_target_reads_as_missing() {
        let property = reference(RelationLimit::None);
        let (seen, hidden) = (Id::now_v7(), Id::now_v7());
        let row = DatabaseRow {
            id: Id::now_v7(),
            title: "Row".to_owned(),
            icon: None,
            position: 0,
            version: 0,
            created_at: TimestampMillis::from_millis(0),
            created_by: Id::nil(),
            updated_at: TimestampMillis::from_millis(0),
            updated_by: Id::nil(),
            has_content: false,
            values: [(
                property.id.to_string(),
                json!([seen.to_string(), hidden.to_string()]),
            )]
            .into_iter()
            .collect(),
            hidden_links: BTreeMap::new(),
            preview: None,
        };
        // The app resolved only what this reader may see.
        let resolved = BTreeMap::from([(
            seen.to_string(),
            RelatedPage {
                title: "Fix login".to_owned(),
                icon: None,
                database_id: Id::nil(),
                key: Some("ENG-12".to_owned()),
                href: Some("/issues/ENG-12".to_owned()),
            },
        )]);
        let shown = cell_display(&property, &row, &HashMap::new(), &resolved, &HashMap::new());
        assert_eq!(shown.words(), "ENG-12 Fix login");
        let none = cell_display(
            &property,
            &row,
            &HashMap::new(),
            &BTreeMap::new(),
            &HashMap::new(),
        );
        assert!(matches!(none, CellDisplay::Empty), "{none:?}");
    }

    #[test]
    fn an_agent_writes_a_reference_by_key_and_reads_key_and_title() {
        use crate::agent::{form_fields, read_value};
        let property = reference(RelationLimit::None);
        let title = Property {
            id: Id::now_v7(),
            name: "Name".to_owned(),
            kind: PropertyKind::Title,
            position: 0,
        };
        let issue = Id::now_v7();
        let find = |target: &str, text: &str| {
            (target == "issue"
                && (text.eq_ignore_ascii_case("eng-12") || text == issue.to_string()))
            .then_some(issue)
        };
        let properties = [title, property.clone()];
        let values = serde_json::Map::from_iter([("Issue".to_owned(), json!(["ENG-12"]))]);
        let fields = form_fields(&properties, None, &values, |_| Vec::new(), find).unwrap();
        assert!(fields.contains(&(format!("p_{}", property.id), issue.to_string())));
        let unknown = serde_json::Map::from_iter([("Issue".to_owned(), json!("ENG-99"))]);
        let error = form_fields(&properties, None, &unknown, |_| Vec::new(), find).unwrap_err();
        assert_eq!(error, "Issue: nothing called \"ENG-99\" that you can see.");

        let mut row = crate::DatabaseRow {
            id: Id::now_v7(),
            title: String::new(),
            icon: None,
            position: 0,
            version: 0,
            created_at: TimestampMillis::from_millis(0),
            created_by: Id::nil(),
            updated_at: TimestampMillis::from_millis(0),
            updated_by: Id::nil(),
            has_content: false,
            values: BTreeMap::new(),
            hidden_links: BTreeMap::new(),
            preview: None,
        };
        row.values
            .insert(property.id.to_string(), json!([issue.to_string()]));
        let resolved = BTreeMap::from([(
            issue.to_string(),
            RelatedPage {
                title: "Fix login".to_owned(),
                icon: None,
                database_id: Id::nil(),
                key: Some("ENG-12".to_owned()),
                href: None,
            },
        )]);
        let read = read_value(&property, &row, &resolved, &HashMap::new());
        assert_eq!(
            read,
            json!([{ "id": issue.to_string(), "key": "ENG-12", "title": "Fix login" }])
        );
        assert_eq!(
            read_value(&property, &row, &BTreeMap::new(), &HashMap::new()),
            json!([])
        );
    }
}
