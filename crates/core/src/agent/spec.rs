//! What an agent asks for, as the forms read it: a property spec as the add-property form's
//! fields, settings as the property editor's edits, an option change as the option form, and a
//! view edit applied to a view's config. An app runs the fields through the same routes and
//! functions its pages use, so a rule lives in one place.
//!
//! The input types derive `serde::Deserialize`, and with the `schemars` feature
//! `schemars::JsonSchema`: their doc comments are the field descriptions an agent reads.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{AgentRule, AgentSort, columns, filter, find_property, option_id, sorts};
use crate::{
    DatabaseView, Id, NumberFormats, Property, PropertyKind, PropertyType, RelationLimit,
    ViewColumn, ViewType, edit, numbers,
};

/// A property as an agent sets it up.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PropertySpec {
    /// Its name, unique in the database.
    pub name: String,
    /// text, number, select, multi_select, status, date, checkbox, url, email, phone, relation,
    /// rollup, formula, reference, created_time, last_edited_time, unique_id.
    #[serde(rename = "type")]
    pub property_type: String,
    #[serde(flatten)]
    pub settings: Settings,
}

/// A property's settings; give only the ones its type uses.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// select, multi_select: option names in order.
    pub options: Option<Vec<String>>,
    /// number: number, number_with_commas, percent or currency.
    pub format: Option<String>,
    /// number with format currency: a three-letter code (EUR, USD, GBP, JPY, CHF or another).
    pub currency: Option<String>,
    /// number with format number: a unit shown after it, like h or kg.
    pub unit: Option<String>,
    /// number: decimal places shown, 0 to 6.
    pub decimals: Option<u8>,
    /// date: relative, short or iso.
    pub date_format: Option<String>,
    /// date: 12h or 24h.
    pub time_format: Option<String>,
    /// formula: the expression, reading properties by name: prop("Hours") * 2.
    pub expression: Option<String>,
    /// relation: the id of the database it links to.
    pub links_to: Option<String>,
    /// relation: "one" for at most one linked row, "many" (the default) for any number.
    pub limit: Option<String>,
    /// relation: also show it on the other database.
    pub two_way: Option<bool>,
    /// reference: what it points at (the app says which targets it has). limit "one" holds
    /// one at most.
    pub points_at: Option<String>,
    /// rollup: the relation (by name) of this same database whose linked rows it reads. To
    /// roll up the other way, make that relation two-way (two_way: true) first: its other side
    /// is then a relation of this database.
    pub rollup_relation: Option<String>,
    /// rollup: the property (by name) of the linked database it reads.
    pub rollup_property: Option<String>,
    /// rollup: sum, average, median, min, max, range, count_all, count_values, count_unique,
    /// count_empty, count_not_empty, percent_empty, percent_not_empty, show_original,
    /// show_unique, checked, unchecked, percent_checked, percent_unchecked, earliest_date,
    /// latest_date, date_range.
    pub rollup_function: Option<String>,
}

/// One change to a select's, multi-select's or status's options.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct OptionChange {
    /// add, rename, delete, move_up, move_down, recolor or regroup.
    pub op: String,
    /// The option's name (not for add).
    pub option: Option<String>,
    /// add, rename: the new name.
    pub name: Option<String>,
    /// recolor: default, gray, brown, orange, yellow, green, blue, purple, pink or red.
    pub color: Option<String>,
    /// status add or regroup: todo, in_progress or done.
    pub group: Option<String>,
}

/// What an agent changes in a view, all by name; each part replaces what the view had.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ViewEdit {
    /// Replaces the view's filter: rules that must all match.
    pub filter: Option<Vec<AgentRule>>,
    /// Replaces the view's sorts.
    pub sort: Option<Vec<AgentSort>>,
    /// Replaces which properties it shows (table columns, card properties), in this order.
    pub shown: Option<Vec<String>>,
    /// A board: the select, multi-select, status or person property its columns are.
    pub group_by: Option<String>,
    /// A table: column widths in pixels by property name: {"Name": 320}; kept within the widths a column can have.
    pub widths: Option<Map<String, Value>>,
    /// A board: columns to hide, by option name, or "No <property>" for the rows without one.
    pub hide_columns: Option<Vec<String>>,
    /// A board: hidden columns to show again, named as for hide_columns.
    pub show_columns: Option<Vec<String>>,
    /// A board: true hides the columns that have no rows, false shows them.
    pub hide_empty_columns: Option<bool>,
}

/// A property's option names, quoted: a name may hold a comma.
#[must_use]
pub fn quoted(kind: &PropertyKind) -> String {
    kind.options()
        .iter()
        .map(|(_, name)| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

fn pair(key: &str, value: &str) -> (String, String) {
    (key.to_owned(), value.to_owned())
}

/// The add-property form's fields for `spec` (`property_form::new_property` reads them), with
/// a rollup's relation and property names resolved to ids. `targets` gives a linked
/// database's properties.
pub fn add_fields(
    spec: &PropertySpec,
    properties: &[Property],
    targets: &dyn Fn(Id) -> Vec<Property>,
) -> Result<Vec<(String, String)>, String> {
    let s = &spec.settings;
    let mut fields = vec![pair("name", &spec.name), pair("type", &spec.property_type)];
    if let Some(options) = &s.options {
        if let Some(name) = options.iter().find(|name| name.contains('\n')) {
            return Err(format!(
                "{}: an option name is one line (\"{name}\").",
                spec.name
            ));
        }
        fields.push(pair("options", &options.join("\n")));
    }
    if let Some(format) = &s.format {
        fields.push(pair("format", format));
    }
    if let Some(expression) = &s.expression {
        fields.push(pair("expression", expression));
    }
    if let Some(target) = &s.links_to {
        fields.push(pair("database", target));
    }
    if s.limit.as_deref() == Some("one") {
        fields.push(pair("limit", "one"));
        fields.push(pair("reference_limit", "one"));
    }
    if let Some(target) = &s.points_at {
        fields.push(pair("target", target));
    }
    if s.two_way == Some(true) {
        fields.push(pair("two_way", "on"));
    }
    fields.extend(rollup_fields(&spec.name, s, properties, targets)?);
    Ok(fields)
}

/// A rollup's three fields with the relation and property named, as ids; none when the
/// settings name no relation and property.
pub fn rollup_fields(
    name: &str,
    s: &Settings,
    properties: &[Property],
    targets: &dyn Fn(Id) -> Vec<Property>,
) -> Result<Vec<(String, String)>, String> {
    let (Some(relation), Some(target)) = (&s.rollup_relation, &s.rollup_property) else {
        return Ok(Vec::new());
    };
    let relation = find_property(properties, relation).map_err(|e| format!("{name}: {e}"))?;
    let PropertyKind::Relation(config) = &relation.kind else {
        return Err(format!("{name}: {} is not a relation.", relation.name));
    };
    let target_properties = targets(config.database_id);
    let target = find_property(&target_properties, target)
        .map_err(|e| format!("{name}: in the linked database: {e}"))?;
    Ok(vec![
        pair("rollup_relation", &relation.id.to_string()),
        pair("rollup_property", &target.id.to_string()),
        pair(
            "rollup_function",
            s.rollup_function.as_deref().unwrap_or("show_original"),
        ),
    ])
}

/// The settings the add-property form does not take (a number's currency, unit and decimals;
/// a date's formats), for [`settings_edits`] on the property just added; `None` when there are
/// none.
#[must_use]
pub fn settings_after_add(spec: &PropertySpec, added: &Property) -> Option<Settings> {
    let s = &spec.settings;
    let needed = matches!(added.kind, PropertyKind::Number(_))
        && (s.currency.is_some() || s.unit.is_some() || s.decimals.is_some())
        || matches!(added.kind, PropertyKind::Date(_))
            && (s.date_format.is_some() || s.time_format.is_some());
    needed.then(|| Settings {
        format: s.format.clone(),
        currency: s.currency.clone(),
        unit: s.unit.clone(),
        decimals: s.decimals,
        date_format: s.date_format.clone(),
        time_format: s.time_format.clone(),
        ..Settings::default()
    })
}

/// The edits `s` makes to `property`, each as the property editor posts it (`action`, then
/// the action's fields); settings it does not give keep their current value. Settings that do
/// not fit its type are refused.
pub fn settings_edits(
    property: &Property,
    s: &Settings,
    properties: &[Property],
    targets: &dyn Fn(Id) -> Vec<Property>,
) -> Result<Vec<Vec<(String, String)>>, String> {
    let mut edits = Vec::new();
    match &property.kind {
        PropertyKind::Number(config)
            if s.format.is_some()
                || s.currency.is_some()
                || s.unit.is_some()
                || s.decimals.is_some() =>
        {
            let format = s.format.clone().unwrap_or_else(|| {
                serde_json::to_value(config.format)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default()
            });
            let code = s
                .currency
                .clone()
                .or_else(|| config.currency.clone())
                .unwrap_or_default();
            let known = numbers::CURRENCIES.iter().any(|(known, _)| *known == code);
            edits.push(vec![
                pair("action", "number"),
                pair("format", &format),
                pair("currency", if known { &code } else { "other" }),
                pair("other", if known { "" } else { &code }),
                pair(
                    "unit",
                    &s.unit
                        .clone()
                        .or_else(|| config.unit.clone())
                        .unwrap_or_default(),
                ),
                pair(
                    "decimals",
                    &s.decimals
                        .or(config.decimals)
                        .map(|d| d.to_string())
                        .unwrap_or_default(),
                ),
            ]);
        }
        PropertyKind::Date(config) if s.date_format.is_some() || s.time_format.is_some() => {
            let name = |value: Value| value.as_str().unwrap_or_default().to_owned();
            edits.push(vec![
                pair("action", "date"),
                pair(
                    "date_format",
                    &s.date_format
                        .clone()
                        .unwrap_or_else(|| name(json!(config.date_format))),
                ),
                pair(
                    "time_format",
                    &s.time_format
                        .clone()
                        .unwrap_or_else(|| name(json!(config.time_format))),
                ),
            ]);
        }
        PropertyKind::Formula(_) if s.expression.is_some() => {
            edits.push(vec![
                pair("action", "formula"),
                pair("expression", s.expression.as_deref().unwrap_or_default()),
            ]);
        }
        PropertyKind::Relation(config) if s.limit.is_some() || s.two_way.is_some() => {
            let one = match s.limit.as_deref() {
                Some(limit) => limit == "one",
                None => config.limit == RelationLimit::One,
            };
            let two_way = s.two_way.unwrap_or(config.synced_property_id.is_some());
            edits.push(vec![
                pair("action", "relation"),
                pair("limit", if one { "one" } else { "none" }),
                pair("two_way", if two_way { "on" } else { "" }),
            ]);
        }
        PropertyKind::Rollup(_) if s.rollup_relation.is_some() || s.rollup_function.is_some() => {
            let mut fields = vec![pair("action", "rollup")];
            fields.extend(rollup_fields(&property.name, s, properties, targets)?);
            if fields.len() == 1 {
                return Err(format!(
                    "{}: give rollup_relation, rollup_property and rollup_function together.",
                    property.name
                ));
            }
            edits.push(fields);
        }
        _ => {
            let given = s.options.is_some()
                || s.format.is_some()
                || s.expression.is_some()
                || s.links_to.is_some()
                || s.date_format.is_some();
            if given {
                return Err(format!(
                    "{}: those settings do not fit a {} property.",
                    property.name,
                    property.kind.property_type().as_str()
                ));
            }
        }
    }
    Ok(edits)
}

/// The types `property` can change to, for a refusal.
fn changes(property: &Property) -> String {
    edit::type_changes(&property.kind)
        .iter()
        .map(|t| t.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The type an agent named for a type change, or why it is not one.
pub fn type_change(property: &Property, name: &str) -> Result<PropertyType, String> {
    PropertyType::parse(name.trim()).ok_or_else(|| {
        format!(
            "Unknown type \"{name}\"; {} can change to: {}.",
            property.name,
            changes(property)
        )
    })
}

/// Why `property` cannot change to `to`, naming the types it can change to.
#[must_use]
pub fn cannot_change(property: &Property, to: PropertyType) -> String {
    format!(
        "{} cannot change to {}; it can change to: {}.",
        property.name,
        to.as_str(),
        changes(property)
    )
}

/// The option form's fields for one change (`action=option`, `op`, `option` as an id, and
/// `name`, `color`, `group` when given), the option named resolved against `current`.
pub fn option_fields(
    current: &Property,
    change: &OptionChange,
) -> Result<Vec<(String, String)>, String> {
    let option = match &change.option {
        Some(name) => Some(option_id(current, name).ok_or_else(|| {
            format!(
                "{}: no option named \"{name}\"; options: {}.",
                current.name,
                quoted(&current.kind)
            )
        })?),
        None => None,
    };
    let op = match change.op.as_str() {
        "move_up" => "up",
        "move_down" => "down",
        "recolor" => "color",
        "regroup" => "group",
        other => other,
    };
    let mut fields = vec![
        pair("action", "option"),
        pair("op", op),
        pair("option", &option.unwrap_or_default()),
    ];
    for (key, value) in [
        ("name", &change.name),
        ("color", &change.color),
        ("group", &change.group),
    ] {
        if let Some(value) = value {
            fields.push(pair(key, value));
        }
    }
    Ok(fields)
}

/// The view named `name` (or with that id).
pub fn find_view<'a>(views: &'a [DatabaseView], name: &str) -> Result<&'a DatabaseView, String> {
    let found: Vec<&DatabaseView> = views
        .iter()
        .filter(|view| view.id.to_string() == name.trim() || view.shown_name() == name.trim())
        .collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err(format!(
            "No view named \"{name}\". Views: {}.",
            views
                .iter()
                .map(|v| format!("\"{}\"", v.name))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        several => Err(format!(
            "{} views are named \"{name}\"; use one of their ids: {}.",
            several.len(),
            several
                .iter()
                .map(|v| v.id.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// A new view's type: table (the default), board or list.
pub fn view_type(name: Option<&str>) -> Result<ViewType, String> {
    match name.map(str::trim) {
        None | Some("table") => Ok(ViewType::Table),
        Some("board") => Ok(ViewType::Board),
        Some("list") => Ok(ViewType::List),
        Some(other) => Err(format!(
            "A view is a table, board or list, not \"{other}\"."
        )),
    }
}

/// A view's new name, trimmed, or why it cannot have it.
pub fn view_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > crate::MAX_NAME_CHARS {
        return Err("A view needs a name of up to 200 characters.".to_owned());
    }
    Ok(name.to_owned())
}

/// Applies `edit` to `view`'s config: filter, sorts, shown properties (in the order given,
/// the title first), grouping, column widths (clamped as the grid's resize is) and a board's
/// hidden columns, then validates the result. Returns the names of what changed
/// (`filter`, `sort`, `shown`, `group_by`, `widths`, `hide_columns`, `show_columns`,
/// `hide_empty_columns`); the app saves the config when it differs from before.
pub fn edit_view(
    view: &mut DatabaseView,
    edit: &ViewEdit,
    properties: &[Property],
    formats: &NumberFormats,
) -> Result<Vec<String>, String> {
    let before = view.config.clone();
    let mut changed = Vec::new();
    if let Some(rules) = &edit.filter {
        view.config.filter = filter(properties, rules, formats)?;
        changed.push("filter".to_owned());
    }
    if let Some(list) = &edit.sort {
        view.config.sorts = sorts(properties, list)?;
        changed.push("sort".to_owned());
    }
    if let Some(shown) = &edit.shown {
        let ids = columns(properties, shown)?;
        for property in properties {
            view.config.set_shown(
                view.view_type,
                properties,
                property,
                ids.contains(&property.id),
            );
        }
        let title = properties
            .iter()
            .find(|p| p.kind == PropertyKind::Title)
            .map(|p| p.id);
        let place = |id: Id| {
            if Some(id) == title {
                0
            } else {
                ids.iter()
                    .position(|shown| *shown == id)
                    .map_or(usize::MAX, |at| at + 1)
            }
        };
        view.config
            .columns
            .sort_by_key(|column| place(column.property_id));
        view.config.card_properties.sort_by_key(|id| place(*id));
        changed.push("shown".to_owned());
    }
    if let Some(group) = &edit.group_by {
        let property = find_property(properties, group)?;
        view.config.group_by = Some(property.id);
        changed.push("group_by".to_owned());
    }
    if let Some(widths) = &edit.widths {
        for (name, width) in widths {
            let property = find_property(properties, name)?;
            let Some(width) = width.as_u64() else {
                return Err(format!("{}: a width is a number of pixels.", property.name));
            };
            let width = ViewColumn::new(property.id, false, Some(width), false).width;
            if !view
                .config
                .columns
                .iter()
                .any(|c| c.property_id == property.id)
            {
                view.config.columns.push(property.column());
            }
            if let Some(column) = view
                .config
                .columns
                .iter_mut()
                .find(|c| c.property_id == property.id)
            {
                column.width = width;
            }
        }
        changed.push("widths".to_owned());
    }
    for (names, hide) in [(&edit.hide_columns, true), (&edit.show_columns, false)] {
        let Some(names) = names else { continue };
        let group_by = view
            .config
            .group_by
            .and_then(|id| properties.iter().find(|p| p.id == id))
            .ok_or("Board columns need a view grouped by a property (group_by).")?;
        for name in names {
            let group = if name.trim() == format!("No {}", group_by.name) {
                None
            } else {
                Some(option_id(group_by, name).ok_or_else(|| {
                    format!(
                        "No column \"{name}\"; columns: \"No {}\", {}.",
                        group_by.name,
                        quoted(&group_by.kind)
                    )
                })?)
            };
            view.config.hidden_groups.retain(|hidden| *hidden != group);
            if hide {
                view.config.hidden_groups.push(group);
            }
        }
        changed.push(if hide { "hide_columns" } else { "show_columns" }.to_owned());
    }
    if let Some(hide) = edit.hide_empty_columns {
        view.config.hide_empty_groups = hide;
        changed.push("hide_empty_columns".to_owned());
    }
    if view.config != before {
        view.config
            .validate(view.view_type, properties)
            .map_err(|field| format!("The view is invalid: {field}."))?;
    }
    Ok(changed)
}
