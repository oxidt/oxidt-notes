//! Notion-like databases without storage or rendering.
//!
//! A database is a list of typed [`Property`] columns, [`DatabaseRow`]s whose `values` hold one
//! JSON value per property id, and saved views ([`ViewConfig`]). This crate owns the rules:
//!
//! - [`PropertyKind`]: the property types and their configs, parsed from and written to JSON;
//! - [`parse_value`] / [`CellValue`]: what a cell of each type accepts, and [`convert`] for a
//!   type change;
//! - [`ViewConfig`]: columns, sorts, nested filters and the per-view-type settings, with
//!   `validate` and `repair` against the current properties;
//! - [`query_rows`]: filters and sorts rows in memory;
//! - [`formula`]: the formula language (parse, type check, evaluate per row);
//! - [`compute`]: fills the rollup and formula cells of rows that were just read;
//! - [`cell_display`]: what a cell shows, with names, colours and number formats resolved;
//! - [`cell_text`]: a cell as plain text, for exports and search;
//! - [`numbers`]: numbers as people type and read them (a percent is typed as 20, stored as 0.2);
//! - [`edit`]: editing a property after it was made: number formats, options, type changes.
//!
//! The app stores properties, values and views however it likes and renders them itself.
//!
//! Ported from [Orbit](https://github.com/coollabsio/orbit) (Apache-2.0); see `NOTICE`.

// Value parsers answer "does not fit" without a reason: callers name the field themselves.
#![allow(clippy::result_unit_err)]

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use thiserror::Error;

pub mod agent;
pub mod board;
pub mod buttons;
pub mod calendar;
pub mod chart;
pub mod computed;
pub mod conflict;
pub mod contact;
pub mod display;
pub mod edit;
pub mod export;
pub mod files;
pub mod form;
pub mod forms;
pub mod formula;
pub mod gallery;
pub mod history;
pub mod levels;
pub mod merge;
pub mod model;
pub mod numbers;
pub mod page_links;
pub mod property_form;
pub mod query;
pub mod references;
pub mod relations;
pub mod rollups;
pub mod text;
mod time;
pub mod timeline;
pub mod tree;
pub mod unique_id;
pub mod values;
pub mod view_config;

pub use buttons::{ButtonAction, ButtonConfig, ButtonPress, MAX_ACTIONS};
pub use calendar::CalendarMode;
pub use computed::{ComputeInput, RelatedPage, compute, is_computed};
pub use contact::{MAX_EMAIL_CHARS, MAX_PHONE_CHARS};
pub use display::{
    CellDisplay, NumberFormats, RAW_CHARS, RowSearch, Tag, cell_display, cell_display_in,
    number_config, raw_text, search_rows, value_display, value_display_in,
};
pub use export::{ExportRow, cell_text, is_number, view_properties};
pub use files::{FileCopies, FileRef, MAX_FILES};
pub use form::{
    filter_value, filter_value_in, property_config, refusal, value_from_form, value_from_form_in,
};
pub use forms::{FormAccess, FormConfig, FormQuestion};
pub use formula::{FormulaConfig, FormulaPreview, FormulaProblem, FormulaSample, Member};
pub use gallery::{CardPreview, CardSize, RowPreview};
/// The zone [`QueryContext`] and [`cell_display_in`] take.
pub use jiff::tz::TimeZone;
pub use model::{
    DateConfig, DateFormat, NumberConfig, NumberFormat, OptionColor, PropertyKind, PropertyType,
    SelectOption, StatusGroup, StatusOption, TimeFormat,
};
pub use numbers::format_number;
pub use query::{PageRequest, QueryContext, RowPage, query_page, query_rows, with_kept};
pub use references::ReferenceConfig;
pub use relations::{MAX_LINKS, RelationConfig, RelationLimit};
pub use rollups::{RollupConfig, RollupFunction, RollupTarget};
pub use time::TimestampMillis;
pub use timeline::TimelineZoom;
pub use unique_id::UniqueIdConfig;
pub use values::{
    CellValue, Conversion, DatePoint, DateValue, accepts_value, convert, display_text, parse_value,
    value_tag,
};
pub use view_config::{
    Calculation, FilterGroup, FilterNode, FilterOperator, FilterRule, FilterValueKind, GroupOp,
    SortDirection, ViewColumn, ViewConfig, ViewSort, ViewType, filter_operators, filter_value_kind,
    rule_text, sortable,
};

/// A row, property, view, database or person. Any UUID.
pub type Id = uuid::Uuid;

pub const MAX_ROWS: i64 = 5_000;
pub const MAX_PROPERTIES: usize = 100;
pub const MAX_VIEWS: usize = 50;
pub const MAX_OPTIONS: usize = 200;
pub const MAX_CELL_ITEMS: usize = 100;
pub const MAX_SORTS: usize = 10;
pub const MAX_RULES: usize = 20;
/// Filter group levels, the root group included.
pub const MAX_FILTER_LEVELS: usize = 3;
pub const MAX_GROUP_CHILDREN: usize = 10;
pub const MAX_TEXT_CHARS: usize = 10_000;
pub const MAX_URL_CHARS: usize = 2_000;
pub const MAX_NAME_CHARS: usize = 200;
const MAX_OPTION_ID_CHARS: usize = 64;
const MIN_WIDTH: u16 = 32;
const MAX_WIDTH: u16 = 1_000;
const DEFAULT_WIDTH: u16 = 200;
const TITLE_WIDTH: u16 = 280;
const RELATIVE_DATES: [&str; 7] = [
    "today",
    "tomorrow",
    "yesterday",
    "one_week_ago",
    "one_week_from_now",
    "one_month_ago",
    "one_month_from_now",
];

/// A property as stored.
#[derive(Clone, Debug)]
pub struct Property {
    pub id: Id,
    pub name: String,
    pub kind: PropertyKind,
    pub position: i64,
}

impl Property {
    /// The column a view gets for this property by default.
    #[must_use]
    pub fn column(&self) -> ViewColumn {
        ViewColumn {
            property_id: self.id,
            width: if self.kind == PropertyKind::Title {
                TITLE_WIDTH
            } else {
                DEFAULT_WIDTH
            },
            hidden: false,
        }
    }

    /// The property as JSON-ready output: its type name and config object.
    #[must_use]
    pub fn output(&self) -> DatabaseProperty {
        DatabaseProperty {
            id: self.id,
            name: self.name.clone(),
            property_type: self.kind.property_type(),
            config: self.kind.config_json(),
            position: self.position,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DatabaseProperty {
    pub id: Id,
    pub name: String,
    #[serde(rename = "type")]
    pub property_type: PropertyType,
    /// By type: `number` `{format, currency?, unit?, decimals?}`; `select` and `multi_select` `{options: [{id, name,
    /// color}]}`; `status` the same with each option's `group`; `date` `{date_format,
    /// time_format}`; `{}` otherwise.
    pub config: Value,
    pub position: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct DatabaseView {
    pub id: Id,
    pub name: String,
    #[serde(rename = "type")]
    pub view_type: ViewType,
    pub config: ViewConfig,
    pub position: i64,
}

/// Why a view whose stored settings cannot be read shows as a table with the default settings.
pub const UNREADABLE_VIEW: &str =
    "Its settings could not be read; it shows the default settings until it is changed.";

impl DatabaseView {
    /// Its name, or for a view nobody named its type ("Table"), which an app shows translated:
    /// a new view is stored without a name, so each reader sees it in their language.
    #[must_use]
    pub fn shown_name(&self) -> &str {
        if self.name.trim().is_empty() {
            self.view_type.label()
        } else {
            &self.name
        }
    }

    /// A stored view as an app reads it, and whether its settings could be read (an unknown
    /// type or settings that do not parse read as a table with the default settings; the next
    /// change to it saves them anew). Reading changes nothing stored.
    #[must_use]
    pub fn read_stored(
        id: Id,
        name: String,
        view_type: &str,
        config: Value,
        position: i64,
    ) -> (Self, bool) {
        let (view_type, config, readable) =
            match (ViewType::parse(view_type), serde_json::from_value(config)) {
                (Some(kind), Ok(config)) => (kind, config, true),
                _ => (ViewType::Table, ViewConfig::default(), false),
            };
        let view = Self {
            id,
            name,
            view_type,
            config,
            position,
        };
        (view, readable)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DatabaseRow {
    pub id: Id,
    pub title: String,
    pub icon: Option<String>,
    /// Manual order among the rows.
    pub position: i64,
    /// Bumped by every title or icon edit; the app's stale-edit token.
    pub version: u64,
    pub created_at: TimestampMillis,
    pub created_by: Id,
    pub updated_at: TimestampMillis,
    pub updated_by: Id,
    /// The row has body text.
    pub has_content: bool,
    /// Values by property id, stored and computed (relations, rollups, formulas); a missing
    /// property is empty.
    pub values: BTreeMap<String, Value>,
    /// Per relation property id: links of the cell to rows the reader cannot read (they are
    /// not in `values`). Absent: none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hidden_links: BTreeMap<String, u64>,
    /// What a gallery card shows of the row; only when a view read with it is a gallery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<RowPreview>,
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("database property was not found")]
    PropertyNotFound,
    #[error("database input is invalid: {field}")]
    Invalid { field: String },
    /// A formula that does not parse or type check.
    #[error("database formula is invalid: {}", .0.message)]
    FormulaInvalid(FormulaProblem),
    /// Stored data this crate cannot read, with the reason for people.
    #[error("stored database data is invalid: {0}")]
    Corrupt(String),
}

/// A stored property that [`Property::from_stored`] cannot read (an unknown type, settings
/// that do not parse): a page lists it apart, read-only, so it can be deleted. Readers that
/// look it up find nothing, as for a deleted property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableProperty {
    pub id: Id,
    pub name: String,
    /// Why, for people (`DatabaseError::Corrupt`).
    pub reason: String,
}

impl Property {
    /// A property from its stored columns: the type name and the config as JSON text.
    pub fn from_stored(
        id: &str,
        name: String,
        property_type: &str,
        config_json: &str,
        position: i64,
    ) -> Result<Self, DatabaseError> {
        let corrupt = |reason: String| DatabaseError::Corrupt(reason);
        let Some(parsed) = PropertyType::parse(property_type) else {
            let shown: String = property_type.chars().take(40).collect();
            return Err(corrupt(format!(
                "Its type \"{shown}\" is not one this app knows."
            )));
        };
        let config: Value = serde_json::from_str(config_json)
            .map_err(|_| corrupt("Its settings are not valid JSON.".to_owned()))?;
        Ok(Self {
            id: id
                .parse()
                .map_err(|_| corrupt("Its id is not valid.".to_owned()))?,
            name,
            kind: PropertyKind::parse(parsed, Some(&config)).map_err(|_| {
                corrupt(format!(
                    "Its settings do not fit a {} property.",
                    parsed.as_str().replace('_', "-")
                ))
            })?,
            position,
        })
    }

    /// A stored property as an app reads it: the property, or what an app shows for one it
    /// cannot read (it can only be deleted). Reading changes nothing stored.
    pub fn read_stored(
        id: Id,
        name: String,
        property_type: &str,
        config: &Value,
        position: i64,
    ) -> Result<Self, UnreadableProperty> {
        Self::from_stored(
            &id.to_string(),
            name.clone(),
            property_type,
            &config.to_string(),
            position,
        )
        .map_err(|error| UnreadableProperty {
            id,
            name,
            reason: match error {
                DatabaseError::Corrupt(reason) => reason,
                other => other.to_string(),
            },
        })
    }
}

impl DatabaseError {
    fn invalid(field: impl Into<String>) -> Self {
        Self::Invalid {
            field: field.into(),
        }
    }
}
