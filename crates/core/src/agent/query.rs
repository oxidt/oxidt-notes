//! Queries by name: filter rules and sorts on property names with the crate's operators,
//! columns, and paging over the rows `query_rows` returns.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{find_property, option_id};
use crate::{
    FilterGroup, FilterOperator, FilterRule, FilterValueKind, Id, NumberFormats, Property,
    PropertyType, SortDirection, ViewSort, filter_operators, filter_value, filter_value_kind,
    number_config, sortable,
};

/// One filter rule as an agent writes it.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AgentRule {
    /// Property name.
    pub property: String,
    /// An operator that fits the property's type: for text contains, equals, starts_with,
    /// ends_with...; for numbers =, !=, >, <, >=, <=; for options is, is_not; for dates
    /// before, after, on_or_before, on_or_after; for any is_empty, is_not_empty. The refusal
    /// lists the ones that fit.
    pub operator: String,
    /// As a cell is written ("High", "20%", "2026-11-20"); a list for any of several options;
    /// none for is_empty and is_not_empty.
    #[serde(default)]
    pub value: Value,
}

/// One sort as an agent writes it.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct AgentSort {
    /// Property name.
    pub property: String,
    /// asc (the default) or desc.
    #[serde(default)]
    pub direction: Option<String>,
}

/// The operator named, by its name or its words; words that several operators share ("is")
/// mean the one that fits the property's type.
fn operator(name: &str, property_type: PropertyType) -> Option<FilterOperator> {
    let name = name.trim();
    let fitting: Vec<FilterOperator> = filter_operators(property_type)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    let named = |op: &FilterOperator| op.as_str() == name || op.label() == name.to_lowercase();
    fitting
        .iter()
        .copied()
        .find(named)
        .or_else(|| FilterOperator::ALL.into_iter().find(named))
}

/// The rules, all of which must match, as the filter of a query. A rule names its property,
/// an operator that fits its type and a value as a cell is written.
pub fn filter(
    properties: &[Property],
    rules: &[AgentRule],
    number_formats: &NumberFormats,
) -> Result<FilterGroup, String> {
    let mut built = Vec::new();
    for rule in rules {
        let property = find_property(properties, &rule.property)?;
        let property_type = property.kind.filter_type();
        let fitting = || {
            filter_operators(property_type)
                .into_iter()
                .map(|(op, _)| op.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let Some(op) = operator(&rule.operator, property_type) else {
            return Err(format!(
                "{}: unknown operator \"{}\"; use one of: {}.",
                property.name,
                rule.operator,
                fitting()
            ));
        };
        let Some(kind) = filter_value_kind(property_type, op) else {
            return Err(format!(
                "{}: \"{}\" does not apply to it; use one of: {}.",
                property.name,
                rule.operator,
                fitting()
            ));
        };
        let texts: Vec<String> = match &rule.value {
            Value::Null => Vec::new(),
            Value::Array(items) => items.iter().map(text_of).collect(),
            other => vec![text_of(other)],
        };
        let value = if kind == FilterValueKind::Ids {
            // Options by name; a list matches any of them.
            let ids: Vec<String> = texts
                .iter()
                .map(|text| option_id(property, text).unwrap_or_else(|| text.clone()))
                .collect();
            if ids.is_empty() {
                return Err(format!("{}: the condition needs a value.", property.name));
            }
            json!(ids)
        } else {
            let text = texts.first().map(String::as_str).unwrap_or_default();
            filter_value(kind, text, number_config(property, number_formats))
                .map_err(|error| format!("{}: {error}", property.name))?
        };
        built.push(FilterRule {
            property_id: property.id,
            operator: op,
            value,
        });
    }
    Ok(FilterGroup::all(built))
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The sorts, first one first.
pub fn sorts(properties: &[Property], sorts: &[AgentSort]) -> Result<Vec<ViewSort>, String> {
    sorts
        .iter()
        .map(|sort| {
            let property = find_property(properties, &sort.property)?;
            if !sortable(&property.kind) {
                return Err(format!("{}: rows do not sort by it.", property.name));
            }
            let direction = match sort.direction.as_deref().map(str::trim) {
                None | Some("" | "asc" | "ascending") => SortDirection::Asc,
                Some("desc" | "descending") => SortDirection::Desc,
                Some(other) => {
                    return Err(format!(
                        "{}: direction \"{other}\" is unknown; use asc or desc.",
                        property.name
                    ));
                }
            };
            Ok(ViewSort {
                property_id: property.id,
                direction,
            })
        })
        .collect()
}

/// The properties named, in order.
pub fn columns(properties: &[Property], names: &[String]) -> Result<Vec<Id>, String> {
    names
        .iter()
        .map(|name| find_property(properties, name).map(|p| p.id))
        .collect()
}

/// For a fixed list only. Use [`crate::query_page`] for rows that can change between calls.
/// One page of `items`: at most `limit` from the position `cursor` names, and the cursor of
/// the next page when there is one. A cursor that is not a position from here starts over.
#[must_use]
pub fn page<T>(items: Vec<T>, limit: usize, cursor: Option<&str>) -> (Vec<T>, Option<String>) {
    let start = cursor
        .and_then(|cursor| cursor.parse::<usize>().ok())
        .unwrap_or_default()
        .min(items.len());
    let end = start.saturating_add(limit.max(1)).min(items.len());
    let next = (end < items.len()).then(|| end.to_string());
    let page = items.into_iter().skip(start).take(end - start).collect();
    (page, next)
}
