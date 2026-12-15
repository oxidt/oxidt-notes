//! The property types of a database and their configs (`PropertyKind`), with select and status
//! options.

use std::collections::{HashMap, HashSet};

use crate::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    ButtonConfig, FormulaConfig, MAX_NAME_CHARS, MAX_OPTION_ID_CHARS, MAX_OPTIONS, RelationConfig,
    RollupConfig, UniqueIdConfig,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyType {
    Title,
    Text,
    Number,
    Select,
    MultiSelect,
    Status,
    Date,
    Person,
    Checkbox,
    Url,
    Email,
    Phone,
    Files,
    UniqueId,
    Relation,
    /// Points at things the app owns outside its databases (`references`).
    Reference,
    Rollup,
    CreatedTime,
    CreatedBy,
    LastEditedTime,
    LastEditedBy,
    Button,
    Formula,
}

impl PropertyType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Text => "text",
            Self::Number => "number",
            Self::Select => "select",
            Self::MultiSelect => "multi_select",
            Self::Status => "status",
            Self::Date => "date",
            Self::Person => "person",
            Self::Checkbox => "checkbox",
            Self::Url => "url",
            Self::Email => "email",
            Self::Phone => "phone",
            Self::Files => "files",
            Self::UniqueId => "unique_id",
            Self::Relation => "relation",
            Self::Reference => "reference",
            Self::Rollup => "rollup",
            Self::CreatedTime => "created_time",
            Self::CreatedBy => "created_by",
            Self::LastEditedTime => "last_edited_time",
            Self::LastEditedBy => "last_edited_by",
            Self::Button => "button",
            Self::Formula => "formula",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        serde_json::from_value(Value::String(value.to_owned())).ok()
    }

    /// Read from the row's page (or, for a button, nothing at all), never stored as a value (and
    /// never set through values).
    pub const fn computed(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::Rollup
                | Self::CreatedTime
                | Self::CreatedBy
                | Self::LastEditedTime
                | Self::LastEditedBy
                | Self::Button
                | Self::Formula
        )
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionColor {
    #[default]
    Default,
    Gray,
    Brown,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
    Red,
}

impl OptionColor {
    /// The ten option colours, in menu order.
    pub const ALL: [Self; 10] = [
        Self::Default,
        Self::Gray,
        Self::Brown,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
    ];

    /// The stored name (`default`, `gray`…).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Gray => "gray",
            Self::Brown => "brown",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Red => "red",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|color| color.as_str() == value)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusGroup {
    #[default]
    Todo,
    InProgress,
    Done,
}

impl StatusGroup {
    pub const ALL: [Self; 3] = [Self::Todo, Self::InProgress, Self::Done];

    /// The stored name (`todo`, `in_progress`, `done`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Done => "done",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.as_str() == value)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberFormat {
    #[default]
    Number,
    NumberWithCommas,
    Percent,
    Currency,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    Relative,
    #[default]
    Short,
    Iso,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum TimeFormat {
    #[serde(rename = "12h")]
    TwelveHour,
    #[default]
    #[serde(rename = "24h")]
    TwentyFourHour,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberConfig {
    #[serde(default)]
    pub format: NumberFormat,
    /// ISO 4217 code, for the `currency` format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// A short unit shown after a plain number (`h`, `kg`); not with percent or currency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Fixed decimal places, 0 to 6; none shows a number as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DateConfig {
    #[serde(default)]
    pub date_format: DateFormat,
    #[serde(default)]
    pub time_format: TimeFormat,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SelectOption {
    pub id: String,
    pub name: String,
    pub color: OptionColor,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StatusOption {
    pub id: String,
    pub name: String,
    pub color: OptionColor,
    pub group: StatusGroup,
}

/// A property's type with its config: a number cannot carry options, a select cannot carry a
/// number format.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyKind {
    Title,
    Text,
    Number(NumberConfig),
    Select(Vec<SelectOption>),
    MultiSelect(Vec<SelectOption>),
    /// Never empty, with at least one `todo` option (the value of a row with no value).
    Status(Vec<StatusOption>),
    Date(DateConfig),
    Person,
    Checkbox,
    Url,
    Email,
    Phone,
    Files,
    UniqueId(UniqueIdConfig),
    /// Links to rows of a database, stored as links.
    Relation(RelationConfig),
    /// Ids of things the app owns, stored as the value (`references`).
    Reference(crate::ReferenceConfig),
    /// Computed on read from the pages of a relation.
    Rollup(RollupConfig),
    /// When the row was made, shown in its own date and time format.
    CreatedTime(DateConfig),
    CreatedBy,
    /// When the row last changed, shown in its own date and time format.
    LastEditedTime(DateConfig),
    LastEditedBy,
    /// Stores no value: a press runs its actions (`buttons`).
    Button(ButtonConfig),
    /// Computed on every read (`formula`); stores no value.
    Formula(FormulaConfig),
}

/// An option as clients send it: a missing id gets a new one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionInput {
    id: Option<String>,
    name: String,
    #[serde(default)]
    color: OptionColor,
    group: Option<StatusGroup>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionsInput {
    #[serde(default)]
    options: Vec<OptionInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyConfig {}

impl PropertyKind {
    #[must_use]
    pub fn property_type(&self) -> PropertyType {
        match self {
            Self::Title => PropertyType::Title,
            Self::Text => PropertyType::Text,
            Self::Number(_) => PropertyType::Number,
            Self::Select(_) => PropertyType::Select,
            Self::MultiSelect(_) => PropertyType::MultiSelect,
            Self::Status(_) => PropertyType::Status,
            Self::Date(_) => PropertyType::Date,
            Self::Person => PropertyType::Person,
            Self::Checkbox => PropertyType::Checkbox,
            Self::Url => PropertyType::Url,
            Self::Email => PropertyType::Email,
            Self::Phone => PropertyType::Phone,
            Self::Files => PropertyType::Files,
            Self::UniqueId(_) => PropertyType::UniqueId,
            Self::Relation(_) => PropertyType::Relation,
            Self::Reference(_) => PropertyType::Reference,
            Self::Rollup(_) => PropertyType::Rollup,
            Self::CreatedTime(_) => PropertyType::CreatedTime,
            Self::CreatedBy => PropertyType::CreatedBy,
            Self::LastEditedTime(_) => PropertyType::LastEditedTime,
            Self::LastEditedBy => PropertyType::LastEditedBy,
            Self::Button(_) => PropertyType::Button,
            Self::Formula(_) => PropertyType::Formula,
        }
    }

    /// The config a new property of `property_type` gets when the client sends none.
    #[must_use]
    pub fn default_for(property_type: PropertyType) -> Self {
        match property_type {
            PropertyType::Title => Self::Title,
            PropertyType::Text => Self::Text,
            PropertyType::Number => Self::Number(NumberConfig::default()),
            PropertyType::Select => Self::Select(Vec::new()),
            PropertyType::MultiSelect => Self::MultiSelect(Vec::new()),
            PropertyType::Status => Self::Status(default_status_options()),
            PropertyType::Date => Self::Date(DateConfig::default()),
            PropertyType::Person => Self::Person,
            PropertyType::Checkbox => Self::Checkbox,
            PropertyType::Url => Self::Url,
            PropertyType::Email => Self::Email,
            PropertyType::Phone => Self::Phone,
            PropertyType::Files => Self::Files,
            PropertyType::UniqueId => Self::UniqueId(UniqueIdConfig::default()),
            // Never reached: both need a config (`parse` refuses none, and a type change to
            // them is refused), so this only keeps the match whole.
            PropertyType::Relation | PropertyType::Rollup | PropertyType::Reference => Self::Text,
            PropertyType::CreatedTime => Self::CreatedTime(DateConfig::default()),
            PropertyType::CreatedBy => Self::CreatedBy,
            PropertyType::LastEditedTime => Self::LastEditedTime(DateConfig::default()),
            PropertyType::LastEditedBy => Self::LastEditedBy,
            PropertyType::Button => Self::Button(ButtonConfig::default()),
            PropertyType::Formula => Self::Formula(FormulaConfig::default()),
        }
    }

    /// Parses `config` for `property_type`; `None` gives the default. Errors name the field path.
    pub fn parse(property_type: PropertyType, config: Option<&Value>) -> Result<Self, String> {
        if let Some(kind) = relation_kind(property_type, config) {
            return kind;
        }
        let Some(config) = config else {
            return Ok(Self::default_for(property_type));
        };
        let invalid = |_| "config".to_owned();
        Ok(match property_type {
            PropertyType::Number => {
                let config: NumberConfig =
                    serde_json::from_value(config.clone()).map_err(invalid)?;
                crate::numbers::check(&config)?;
                Self::Number(config)
            }
            PropertyType::Date => {
                Self::Date(serde_json::from_value(config.clone()).map_err(invalid)?)
            }
            PropertyType::CreatedTime => {
                Self::CreatedTime(serde_json::from_value(config.clone()).map_err(invalid)?)
            }
            PropertyType::LastEditedTime => {
                Self::LastEditedTime(serde_json::from_value(config.clone()).map_err(invalid)?)
            }
            PropertyType::UniqueId => Self::UniqueId(UniqueIdConfig::parse(config)?),
            PropertyType::Button => Self::Button(ButtonConfig::parse(config)?),
            PropertyType::Formula => Self::Formula(FormulaConfig::parse(config)?),
            PropertyType::Select | PropertyType::MultiSelect | PropertyType::Status => {
                let input: OptionsInput =
                    serde_json::from_value(config.clone()).map_err(invalid)?;
                let options = parse_options(input.options, property_type == PropertyType::Status)?;
                match property_type {
                    PropertyType::Select => Self::Select(select_options(options)),
                    PropertyType::MultiSelect => Self::MultiSelect(select_options(options)),
                    _ => {
                        if !options
                            .iter()
                            .any(|option| option.group == StatusGroup::Todo)
                        {
                            return Err("config.options".to_owned());
                        }
                        Self::Status(options)
                    }
                }
            }
            _ => {
                let _: EmptyConfig = serde_json::from_value(config.clone()).map_err(invalid)?;
                Self::default_for(property_type)
            }
        })
    }

    #[must_use]
    pub fn config_json(&self) -> Value {
        let options = |options: &[SelectOption]| json!({ "options": options });
        match self {
            Self::Number(config) => json!(config),
            Self::Date(config) | Self::CreatedTime(config) | Self::LastEditedTime(config) => {
                json!(config)
            }
            Self::Select(list) | Self::MultiSelect(list) => options(list),
            Self::Status(list) => json!({ "options": list }),
            Self::Relation(config) => json!(config),
            Self::Reference(config) => json!(config),
            Self::Rollup(config) => json!(config),
            Self::UniqueId(config) => json!(config),
            Self::Button(config) => json!(config),
            Self::Formula(config) => config.to_json(),
            _ => json!({}),
        }
    }

    /// `(id, name)` of each option, in order; empty for types without options.
    pub fn options(&self) -> Vec<(&str, &str)> {
        match self {
            Self::Select(list) | Self::MultiSelect(list) => list
                .iter()
                .map(|option| (option.id.as_str(), option.name.as_str()))
                .collect(),
            Self::Status(list) => list
                .iter()
                .map(|option| (option.id.as_str(), option.name.as_str()))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn has_option(&self, id: &str) -> bool {
        self.options().iter().any(|(option, _)| *option == id)
    }

    /// The same kind with a new id for each option, and the map of old id → new id.
    pub fn with_new_option_ids(&self) -> (Self, HashMap<String, String>) {
        let mut ids = HashMap::new();
        let mut fresh = |id: &str| {
            let next = Id::now_v7().to_string();
            ids.insert(id.to_owned(), next.clone());
            next
        };
        let mut select = |option: &SelectOption| SelectOption {
            id: fresh(&option.id),
            ..option.clone()
        };
        let kind = match self {
            Self::Select(list) => Self::Select(list.iter().map(&mut select).collect()),
            Self::MultiSelect(list) => Self::MultiSelect(list.iter().map(&mut select).collect()),
            Self::Status(list) => Self::Status(
                list.iter()
                    .map(|option| StatusOption {
                        id: fresh(&option.id),
                        ..option.clone()
                    })
                    .collect(),
            ),
            other => other.clone(),
        };
        (kind, ids)
    }
}

/// The kind of a relation or rollup from its config (both need one); `None` for other types.
fn relation_kind(
    property_type: PropertyType,
    config: Option<&Value>,
) -> Option<Result<PropertyKind, String>> {
    fn from<T: serde::de::DeserializeOwned>(config: Option<&Value>) -> Result<T, String> {
        config
            .and_then(|config| serde_json::from_value(config.clone()).ok())
            .ok_or_else(|| "config".to_owned())
    }
    Some(match property_type {
        PropertyType::Relation => from(config).map(PropertyKind::Relation),
        PropertyType::Rollup => from(config).map(PropertyKind::Rollup),
        PropertyType::Reference => from::<crate::ReferenceConfig>(config)
            .and_then(|config| config.check().map(|()| PropertyKind::Reference(config))),
        _ => return None,
    })
}

/// The name of a copy (a duplicated view, property or database) in its maker's language:
/// the template `{name} (copy)` through `tr`, the app's translator (German: `{name} (Kopie)`),
/// within the name limit: a long name is cut, never the mark. An agent passes
/// `&str::to_owned` and gets `Plan (copy)`.
#[must_use]
pub fn copy_name(name: &str, tr: &dyn Fn(&str) -> String) -> String {
    let template = tr(COPY_NAME);
    let mark = template.replace("{name}", "").chars().count();
    let kept: String = name
        .trim()
        .chars()
        .take(MAX_NAME_CHARS.saturating_sub(mark))
        .collect();
    template.replace("{name}", kept.trim_end())
}

/// The catalog key of [`copy_name`].
pub const COPY_NAME: &str = "{name} (copy)";

pub fn default_status_options() -> Vec<StatusOption> {
    [
        ("Not started", OptionColor::Default, StatusGroup::Todo),
        ("In progress", OptionColor::Blue, StatusGroup::InProgress),
        ("Done", OptionColor::Green, StatusGroup::Done),
    ]
    .into_iter()
    .map(|(name, color, group)| StatusOption {
        id: Id::now_v7().to_string(),
        name: name.to_owned(),
        color,
        group,
    })
    .collect()
}

pub fn select_options(options: Vec<StatusOption>) -> Vec<SelectOption> {
    options
        .into_iter()
        .map(|option| SelectOption {
            id: option.id,
            name: option.name,
            color: option.color,
        })
        .collect()
}

/// Validates options (ids unique and short, names 1–200 characters, at most 200). `group` is only
/// allowed for a status; without one an option is `todo`.
fn parse_options(input: Vec<OptionInput>, status: bool) -> Result<Vec<StatusOption>, String> {
    if input.len() > MAX_OPTIONS {
        return Err("config.options".to_owned());
    }
    let mut seen = HashSet::new();
    input
        .into_iter()
        .enumerate()
        .map(|(index, option)| {
            let path = |field: &str| format!("config.options[{index}].{field}");
            let id = option.id.unwrap_or_else(|| Id::now_v7().to_string());
            if id.is_empty()
                || id.chars().count() > MAX_OPTION_ID_CHARS
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
                || !seen.insert(id.clone())
            {
                return Err(path("id"));
            }
            let name = option.name.trim().to_owned();
            if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
                return Err(path("name"));
            }
            if option.group.is_some() && !status {
                return Err(path("group"));
            }
            Ok(StatusOption {
                id,
                name,
                color: option.color,
                group: option.group.unwrap_or_default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    #[test]
    fn a_copy_is_named_in_its_makers_language() {
        let german = |key: &str| key.replace("(copy)", "(Kopie)");
        assert_eq!(copy_name("Plan", &german), "Plan (Kopie)");
        assert_eq!(copy_name("Plan", &str::to_owned), "Plan (copy)");
        // A long name is cut; the mark stays whole.
        let long = "x".repeat(MAX_NAME_CHARS);
        let copy = copy_name(&long, &german);
        assert_eq!(copy.chars().count(), MAX_NAME_CHARS);
        assert!(copy.ends_with(" (Kopie)"));
    }
}
