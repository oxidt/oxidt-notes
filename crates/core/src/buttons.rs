//! Button properties. A button stores no value: its config lists up to [`MAX_ACTIONS`] data
//! actions. On a press the app runs `set_values` on the pressed row and `add_row` on this or
//! another database, in one transaction so a failed action rolls back every earlier one, with
//! the values that [`ButtonPress::resolve`] returns. `open_url` runs on the client afterwards.
//!
//! Action values are sent as in `PATCH …/rows/{row_id}/values`, with placeholders resolved at the
//! press: `"me"` in a person value, `"today"` and `"now"` as a date (or as its `start`), and, in
//! `add_row` only, `"this_row"` (the pressed row's id, for a relation) and a string under the
//! title property (the new row's title). Values of properties that no longer exist are skipped,
//! so a deleted property does not break the button.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::values::valid_url;
use crate::{Id, MAX_CELL_ITEMS, MAX_NAME_CHARS, Property, PropertyKind};

pub const MAX_ACTIONS: usize = 5;
const MAX_CONFIRM_CHARS: usize = 500;
/// A row title, as `POST …/rows` takes it.
const MAX_TITLE_CHARS: usize = 500;
const ME: &str = "me";
const TODAY: &str = "today";
const NOW: &str = "now";
const THIS_ROW: &str = "this_row";

/// A button property's config.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonConfig {
    /// What the button shows, at most 200 characters; empty shows the property name.
    #[serde(default)]
    pub label: String,
    /// Run in order on a press, at most 5, with at most one `open_url`.
    #[serde(default)]
    pub actions: Vec<ButtonAction>,
    /// A question the client asks before the press runs (at most 500 characters).
    #[serde(default)]
    pub confirm: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ButtonAction {
    /// Writes values on the pressed row.
    SetValues { values: BTreeMap<Id, Value> },
    /// Adds a row (last) to this or another database of the workspace.
    AddRow {
        database_id: Id,
        #[serde(default)]
        values: BTreeMap<Id, Value>,
    },
    /// Opens an `http(s)` URL on the client after the server actions.
    OpenUrl { url: String },
}

impl ButtonConfig {
    /// Parses a stored or sent config; errors name the field path.
    pub fn parse(config: &Value) -> Result<Self, String> {
        let mut config: Self =
            serde_json::from_value(config.clone()).map_err(|_| "config".to_owned())?;
        config.label = config.label.trim().to_owned();
        if config.label.chars().count() > MAX_NAME_CHARS {
            return Err("config.label".to_owned());
        }
        config.confirm = config
            .confirm
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        if config
            .confirm
            .as_ref()
            .is_some_and(|text| text.chars().count() > MAX_CONFIRM_CHARS)
        {
            return Err("config.confirm".to_owned());
        }
        if config.actions.len() > MAX_ACTIONS {
            return Err("config.actions".to_owned());
        }
        let mut urls = 0;
        for (index, action) in config.actions.iter().enumerate() {
            let at = |field: &str| format!("config.actions[{index}].{field}");
            match action {
                ButtonAction::SetValues { values } | ButtonAction::AddRow { values, .. } => {
                    if values.len() > MAX_CELL_ITEMS {
                        return Err(at("values"));
                    }
                }
                ButtonAction::OpenUrl { url } => {
                    urls += 1;
                    if urls > 1 || !valid_url(url) {
                        return Err(at("url"));
                    }
                }
            }
        }
        Ok(config)
    }
}

/// What the placeholders of a press stand for.
pub struct ButtonPress {
    /// Who pressed: `"me"` in a person value.
    pub actor_id: Id,
    /// The pressed row: `"this_row"` in an `add_row` relation value.
    pub row_id: Id,
    /// `"today"`, as `YYYY-MM-DD`.
    pub today: String,
    /// `"now"`, as `YYYY-MM-DDTHH:MM:SSZ`.
    pub now: String,
}

impl ButtonPress {
    /// `values` with placeholders resolved, for the properties that still exist. In `add_row`
    /// (`adding`), `"this_row"` is the pressed row and the title property's string is returned
    /// as the title.
    #[must_use]
    pub fn resolve(
        &self,
        properties: &[Property],
        values: &BTreeMap<Id, Value>,
        adding: bool,
    ) -> (Option<String>, Vec<(Id, Value)>) {
        let mut title = None;
        let mut resolved = Vec::with_capacity(values.len());
        for (id, raw) in values {
            let Some(property) = properties.iter().find(|property| property.id == *id) else {
                continue;
            };
            if adding && property.kind == PropertyKind::Title {
                match raw.as_str() {
                    Some(text) => title = Some(text.trim().chars().take(MAX_TITLE_CHARS).collect()),
                    None => resolved.push((*id, raw.clone())),
                }
                continue;
            }
            resolved.push((*id, self.value(&property.kind, raw, adding)));
        }
        (title, resolved)
    }

    fn value(&self, kind: &PropertyKind, raw: &Value, adding: bool) -> Value {
        if adding && raw == THIS_ROW {
            return json!([self.row_id.to_string()]);
        }
        match kind {
            PropertyKind::Person => {
                let me = json!(self.actor_id.to_string());
                match raw {
                    Value::String(text) if text == ME => json!([me]),
                    Value::Array(items) => {
                        let mut seen = HashSet::new();
                        Value::Array(
                            items
                                .iter()
                                .map(|item| if item == ME { me.clone() } else { item.clone() })
                                .filter(|item| seen.insert(item.to_string()))
                                .collect(),
                        )
                    }
                    other => other.clone(),
                }
            }
            PropertyKind::Date(_) => {
                let point = |value: &Value| match value.as_str() {
                    Some(TODAY) => Some(self.today.clone()),
                    Some(NOW) => Some(self.now.clone()),
                    _ => None,
                };
                if let Some(start) = point(raw) {
                    return json!({ "start": start, "end": null });
                }
                let mut raw = raw.clone();
                if let Some(map) = raw.as_object_mut() {
                    for key in ["start", "end"] {
                        if let Some(point) = map.get(key).and_then(point) {
                            map.insert(key.to_owned(), json!(point));
                        }
                    }
                }
                raw
            }
            _ => raw.clone(),
        }
    }
}
