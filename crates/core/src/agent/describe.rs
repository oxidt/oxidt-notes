//! A database as an agent reads it before working with it: every property with how its value
//! is written and an example, and the views with their filters and sorts in words.

use serde_json::{Map, Value, json};

use super::values::writable;
use crate::numbers::suffix_hint;
use crate::{
    DatabaseView, FilterNode, Id, NumberFormat, NumberFormats, Property, PropertyKind,
    RelationLimit, UnreadableProperty, formula, rule_text, view_properties,
};

/// How a value of `property` is written, in a sentence, and an example of one. `target` is
/// the name of the database a relation links to (`None`: deleted).
#[must_use]
pub fn property_text(property: &Property, target: Option<&str>) -> (String, Value) {
    let options = || {
        property
            .kind
            .options()
            .iter()
            .map(|(_, name)| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    // Quoted: an option's name may hold a comma.
    let listed = || {
        options()
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let first = || {
        options()
            .into_iter()
            .next()
            .map_or(Value::Null, Value::String)
    };
    match &property.kind {
        PropertyKind::Title => (
            "The row's title, as text.".to_owned(),
            json!("Write the brief"),
        ),
        PropertyKind::Text => ("Text.".to_owned(), json!("Some text")),
        PropertyKind::Number(config) => {
            let (how, example) = match (config.format, suffix_hint(config)) {
                (NumberFormat::Percent, _) => (
                    "A percent as people type it: 20 or \"20%\" (stored as 0.2).".to_owned(),
                    json!("20%"),
                ),
                (NumberFormat::Currency, mark) => (
                    format!(
                        "An amount in {}, as a number or text: 1234.5 or \"1234.5 {}\".",
                        config.currency.as_deref().unwrap_or("EUR"),
                        mark.clone().unwrap_or_default()
                    ),
                    json!(format!("1234.5 {}", mark.unwrap_or_default()).trim_end()),
                ),
                (_, Some(unit)) => (
                    format!("A number of {unit}: 16 or \"16 {unit}\"; a decimal comma works too."),
                    json!(format!("16 {unit}")),
                ),
                (_, None) => (
                    "A number: 12 or 12.5; a decimal comma works too.".to_owned(),
                    json!(12),
                ),
            };
            (how, example)
        }
        PropertyKind::Select(_) => (format!("One option name: {}.", listed()), first()),
        PropertyKind::Status(_) => (
            format!("One status name: {}. Empty reads as the first.", listed()),
            first(),
        ),
        PropertyKind::MultiSelect(_) => (
            format!("A list of option names from: {}.", listed()),
            json!(options().into_iter().take(2).collect::<Vec<_>>()),
        ),
        PropertyKind::Date(_) => (
            "A day \"YYYY-MM-DD\", a time in RFC 3339, or a range \"start/end\".".to_owned(),
            json!("2026-11-20"),
        ),
        PropertyKind::Checkbox => ("true or false.".to_owned(), json!(true)),
        PropertyKind::Url => (
            "A web address starting with https:// or http://.".to_owned(),
            json!("https://example.com"),
        ),
        PropertyKind::Email => ("An email address.".to_owned(), json!("name@example.com")),
        PropertyKind::Phone => ("A phone number.".to_owned(), json!("+49 30 1234567")),
        PropertyKind::Relation(config) => {
            let target = target.unwrap_or("a deleted database");
            let limit = if config.limit == RelationLimit::One {
                " At most one."
            } else {
                ""
            };
            (
                format!(
                    "Rows of {target} (database {}): a list of their titles or ids.{limit}",
                    config.database_id
                ),
                json!(["A row title"]),
            )
        }
        PropertyKind::Reference(config) => (
            format!(
                "Things the app calls {}: a list of their keys or ids.{}",
                config.target,
                if config.limit == RelationLimit::One {
                    " At most one."
                } else {
                    ""
                }
            ),
            json!(["KEY-1"]),
        ),
        PropertyKind::Rollup(config) => (
            format!(
                "Computed: the {} of a property over a relation's rows. Read-only.",
                config.function.as_str().replace('_', " ")
            ),
            Value::Null,
        ),
        PropertyKind::Formula(_) => (
            "Computed by its formula (see `formula`). Read-only.".to_owned(),
            Value::Null,
        ),
        kind => (
            format!(
                "Read-only ({}).",
                kind.property_type().as_str().replace('_', " ")
            ),
            Value::Null,
        ),
    }
}

/// A database for an agent: its title, its properties (name, type, how a value is written,
/// an example, options, a relation's target, whether it is read-only), the properties that
/// cannot be read with why, and its views with filter, sort, shown properties and grouping
/// in words. `targets` names a relation's database (`None`: deleted). Everything in it was
/// written by people, so an app puts it under `untrusted_content`.
#[must_use]
pub fn describe(
    title: &str,
    properties: &[Property],
    unreadable: &[UnreadableProperty],
    views: &[DatabaseView],
    targets: impl Fn(Id) -> Option<String>,
    number_formats: &NumberFormats,
) -> Value {
    let ambiguous = super::ambiguous_names(properties, unreadable);
    let key = |p: &Property| super::property_key(&ambiguous, p.id, &p.name);
    let described: Vec<Value> = properties
        .iter()
        .map(|property| {
            let target = match &property.kind {
                PropertyKind::Relation(config) => targets(config.database_id),
                _ => None,
            };
            let (how, example) = property_text(property, target.as_deref());
            let mut entry = Map::new();
            entry.insert("name".into(), json!(property.name));
            if ambiguous.contains(property.name.as_str()) {
                entry.insert("id".into(), json!(property.id));
            }
            entry.insert("type".into(), json!(property.kind.property_type().as_str()));
            entry.insert("write".into(), json!(how));
            if !writable(&property.kind) {
                entry.insert("read_only".into(), json!(true));
            }
            if !example.is_null() {
                entry.insert("example".into(), example);
            }
            let options: Vec<&str> = property
                .kind
                .options()
                .iter()
                .map(|(_, name)| *name)
                .collect();
            if !options.is_empty() {
                entry.insert("options".into(), json!(options));
            }
            if let PropertyKind::Formula(config) = &property.kind {
                entry.insert(
                    "formula".into(),
                    json!(formula::readable(properties, &config.expression)),
                );
            }
            if let PropertyKind::Rollup(config) = &property.kind {
                let relation = properties
                    .iter()
                    .find(|p| p.id == config.relation_property_id)
                    .map(|p| p.name.clone());
                entry.insert(
                    "rollup".into(),
                    json!({ "relation": relation, "function": config.function.as_str() }),
                );
            }
            Value::Object(entry)
        })
        .collect();
    let views: Vec<Value> = views
        .iter()
        .map(|view| {
            let name_of = |id: Id| properties.iter().find(|p| p.id == id).map(key);
            let filter: Vec<String> = view
                .config
                .filter
                .children
                .iter()
                .filter_map(|node| match node {
                    FilterNode::Rule(rule) => {
                        let property = properties.iter().find(|p| p.id == rule.property_id)?;
                        Some(rule_text(property, rule, number_formats))
                    }
                    FilterNode::Group(_) => Some("(a nested group of rules)".to_owned()),
                })
                .collect();
            let sort: Vec<String> = view
                .config
                .sorts
                .iter()
                .filter_map(|sort| {
                    Some(format!(
                        "{}, {}",
                        name_of(sort.property_id)?,
                        sort.direction.label()
                    ))
                })
                .collect();
            let shown: Vec<String> = view_properties(properties, view)
                .into_iter()
                .map(key)
                .collect();
            let mut entry = json!({
                "id": view.id,
                "name": view.shown_name(),
                "type": view.view_type.as_str(),
                "shown": shown,
            });
            if !filter.is_empty() {
                entry["filter"] = json!(filter);
            }
            if !sort.is_empty() {
                entry["sort"] = json!(sort);
            }
            if let Some(group) = view.config.group_by.and_then(name_of) {
                entry["group_by"] = json!(group);
            }
            if let Some(chart) = view.config.chart {
                entry["chart"] = json!({
                    "kind": chart.kind,
                    "metric": chart.metric.and_then(name_of),
                    "group_by": chart.group_by.and_then(name_of),
                    "aggregate": if chart.metric.is_none() {
                        json!("count")
                    } else if chart.group_by.is_some() {
                        json!(chart.aggregate)
                    } else {
                        Value::Null
                    },
                });
            }
            // Widths set apart from the default, and a board's hidden columns, by name.
            let widths: Map<String, Value> = view
                .config
                .columns
                .iter()
                .filter(|column| {
                    properties
                        .iter()
                        .find(|p| p.id == column.property_id)
                        .is_some_and(|p| column.width != p.column().width)
                })
                .filter_map(|column| Some((name_of(column.property_id)?, json!(column.width))))
                .collect();
            if view.view_type == crate::ViewType::Table && !widths.is_empty() {
                entry["widths"] = Value::Object(widths);
            }
            let grouped = view
                .config
                .group_by
                .and_then(|id| properties.iter().find(|p| p.id == id));
            if let Some(grouped) = grouped
                && !view.config.hidden_groups.is_empty()
            {
                let options = grouped.kind.options();
                let hidden: Vec<String> = view
                    .config
                    .hidden_groups
                    .iter()
                    .map(|group| match group {
                        None => format!("No {}", grouped.name),
                        Some(id) => options
                            .iter()
                            .find(|(option, _)| option == id)
                            .map_or_else(|| id.clone(), |(_, name)| (*name).to_owned()),
                    })
                    .collect();
                entry["hidden_columns"] = json!(hidden);
            }
            entry
        })
        .collect();
    let mut out = json!({ "title": title, "properties": described, "views": views });
    if !unreadable.is_empty() {
        out["unreadable_properties"] = json!(
            unreadable
                .iter()
                .map(|p| json!({ "name": p.name, "id": p.id, "reason": p.reason }))
                .collect::<Vec<_>>()
        );
    }
    out
}
