//! Version history of pages and rows, as rules an app stores: when a save adds a version or
//! folds into the latest one, what a row's snapshot holds, and what restoring one does to
//! values whose property has changed since. The app supplies storage, time and the actor.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{DatabaseRow, Id, Property, PropertyKind, parse_value};

/// Saves by one actor within this many minutes of a version's first save fold into it, so
/// typing does not make a version per keystroke.
pub const FOLD_MINUTES: i64 = 5;
/// The versions a page or row keeps; past this, the oldest go.
pub const KEPT_VERSIONS: usize = 100;

/// Why a version exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionKind {
    /// Someone's saves.
    Edit,
    /// A restore of an earlier version (the restored content).
    Restore,
    /// A text that lost a conflict, kept so no choice destroys writing.
    Conflict,
}

impl VersionKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Restore => "restore",
            Self::Conflict => "conflict",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "edit" => Some(Self::Edit),
            "restore" => Some(Self::Restore),
            "conflict" => Some(Self::Conflict),
            _ => None,
        }
    }

    /// For people: "Edited", "Restored", "Conflict copy".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Edit => "Edited",
            Self::Restore => "Restored",
            Self::Conflict => "Conflict copy",
        }
    }
}

/// Whether a save by `next` at `now` folds into the latest version (by `latest`, first saved
/// at `latest_at`, both in milliseconds) rather than adding one. Only edits fold, so restores
/// and conflict copies stay in the history as they were.
#[must_use]
pub fn folds(latest_kind: VersionKind, latest_at: i64, latest: &str, next: &str, now: i64) -> bool {
    latest_kind == VersionKind::Edit
        && latest == next
        && now.saturating_sub(latest_at) < FOLD_MINUTES * 60_000
}

/// A row at a point in time: its title, its body, and the values people typed, by property
/// id. Relations (links live apart and change from both sides) and computed values are not
/// kept. `properties` lists the typed properties the row's database had then, so a restore
/// can tell "had no value" from "did not exist yet".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RowSnapshot {
    pub title: String,
    pub body: String,
    pub values: BTreeMap<String, Value>,
    pub properties: Vec<Id>,
}

/// Whether a property's values are typed and kept in a row's snapshot.
#[must_use]
pub const fn kept(kind: &PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Select(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Status(_)
            | PropertyKind::Date(_)
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
    )
}

/// The snapshot of `row` (with its stored values) under `properties`, and its `body`.
#[must_use]
pub fn row_snapshot(properties: &[Property], row: &DatabaseRow, body: &str) -> RowSnapshot {
    snapshot_of(properties, &row.title, body, &row.values)
}

/// The snapshot of a row from its parts: title, body and stored values by property id.
#[must_use]
pub fn snapshot_of(
    properties: &[Property],
    title: &str,
    body: &str,
    values: &BTreeMap<String, Value>,
) -> RowSnapshot {
    let typed: Vec<&Property> = properties.iter().filter(|p| kept(&p.kind)).collect();
    RowSnapshot {
        title: title.to_owned(),
        body: body.to_owned(),
        values: typed
            .iter()
            .filter_map(|p| {
                let key = p.id.to_string();
                values
                    .get(&key)
                    .filter(|value| !value.is_null())
                    .map(|value| (key, value.clone()))
            })
            .collect(),
        properties: typed.iter().map(|p| p.id).collect(),
    }
}

/// What restoring a row's snapshot writes: each value to set (`None` clears it), and a
/// sentence for each value it leaves alone and why.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestorePlan {
    pub values: Vec<(Id, Option<Value>)>,
    pub skipped: Vec<String>,
}

/// The plan for restoring `snapshot` under today's `properties`:
/// - a property that existed then gets its value back, or is cleared if it had none;
/// - a property added since is left as it is (the snapshot knows nothing of it);
/// - a property deleted since is gone, so its old value is not written anywhere;
/// - a value that no longer fits its property (its type changed) is left as it is now.
#[must_use]
pub fn restore_plan(properties: &[Property], snapshot: &RowSnapshot) -> RestorePlan {
    let mut plan = RestorePlan::default();
    for property in properties.iter().filter(|p| kept(&p.kind)) {
        if !snapshot.properties.contains(&property.id) {
            continue;
        }
        match snapshot.values.get(&property.id.to_string()) {
            None => plan.values.push((property.id, None)),
            Some(old) => match parse_value(&property.kind, old) {
                Ok(value) => plan.values.push((property.id, value.map(|v| v.to_json()))),
                Err(()) => plan.skipped.push(format!(
                    "{} keeps its current value: the old one no longer fits it.",
                    property.name
                )),
            },
        }
    }
    let gone = snapshot
        .properties
        .iter()
        .filter(|id| !properties.iter().any(|p| p.id == **id))
        .count();
    if gone > 0 {
        plan.skipped.push(if gone == 1 {
            "1 property it had was deleted since.".to_owned()
        } else {
            format!("{gone} properties it had were deleted since.")
        });
    }
    plan
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::TimestampMillis;

    fn property(name: &str, property_type: &str, config: Value) -> Property {
        Property::from_stored(
            &Id::now_v7().to_string(),
            name.to_owned(),
            property_type,
            &config.to_string(),
            0,
        )
        .unwrap()
    }

    #[test]
    fn saves_by_one_actor_within_five_minutes_fold() {
        let minute = 60_000;
        assert!(folds(VersionKind::Edit, 0, "you", "you", 4 * minute));
        assert!(!folds(VersionKind::Edit, 0, "you", "you", 5 * minute));
        assert!(!folds(VersionKind::Edit, 0, "you", "agent", minute));
        assert!(!folds(VersionKind::Restore, 0, "you", "you", minute));
        assert!(!folds(VersionKind::Conflict, 0, "you", "you", minute));
    }

    #[test]
    fn a_row_snapshot_restores_what_still_fits() {
        let hours = property("Hours", "number", json!({}));
        let note = property("Note", "text", json!({}));
        let gone = property("Gone", "text", json!({}));
        let formula = property("Twice", "formula", json!({ "expression": "1 + 1" }));
        let then = vec![hours.clone(), note.clone(), gone.clone(), formula.clone()];
        let row = DatabaseRow {
            id: Id::now_v7(),
            title: "Brief".to_owned(),
            icon: None,
            position: 0,
            version: 0,
            created_at: TimestampMillis::from_millis(0),
            created_by: Id::nil(),
            updated_at: TimestampMillis::from_millis(0),
            updated_by: Id::nil(),
            has_content: false,
            values: [
                (hours.id.to_string(), json!(12)),
                (gone.id.to_string(), json!("old")),
                (formula.id.to_string(), json!(2)),
            ]
            .into_iter()
            .collect(),
            hidden_links: BTreeMap::new(),
            preview: None,
        };
        let snapshot = row_snapshot(&then, &row, "# Plan");
        assert_eq!(snapshot.title, "Brief");
        assert_eq!(snapshot.body, "# Plan");
        // Computed values are not kept.
        assert_eq!(snapshot.values.len(), 2);
        assert_eq!(snapshot.properties, [hours.id, note.id, gone.id]);

        // Since then: Gone was deleted, Note became a number, a new property was added.
        let note_now = Property {
            kind: PropertyKind::Number(Default::default()),
            ..note.clone()
        };
        let added = property("Added", "text", json!({}));
        let hours_then_text = Property {
            kind: PropertyKind::Text,
            ..hours.clone()
        };
        let plan = restore_plan(&[hours.clone(), note_now, added.clone()], &snapshot);
        // Hours gets 12 back; Note had no value, so it is cleared; Added is left alone.
        assert_eq!(
            plan.values,
            vec![(hours.id, Some(json!(12.0))), (note.id, None)]
        );
        assert_eq!(
            plan.skipped,
            vec!["1 property it had was deleted since.".to_owned()]
        );
        // A value that no longer fits its property stays as it is.
        let plan = restore_plan(&[hours_then_text], &snapshot);
        assert!(plan.values.is_empty());
        assert_eq!(
            plan.skipped[0],
            "Hours keeps its current value: the old one no longer fits it."
        );
    }
}
