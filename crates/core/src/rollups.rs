//! Rollup properties: a value computed on read from one property of the pages a
//! relation of the same row links to. Only related pages the reader can read count (the relation
//! pass already left the others out).
//!
//! Result shapes in `values`: a number for the count, percent (0 to 1), number and checkbox
//! functions; a date value `{start, end}` for the date functions; a list of display texts for
//! `show_original` and `show_unique`. An empty result is left out, as an empty stored value.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::formula::Member;
use crate::{
    CellValue, DatabaseError, DatabaseRow, Id, NumberConfig, NumberFormat, Property, PropertyKind,
    RelatedPage, TimestampMillis, display_text, parse_value,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollupFunction {
    ShowOriginal,
    ShowUnique,
    CountAll,
    CountValues,
    CountUnique,
    CountEmpty,
    CountNotEmpty,
    PercentEmpty,
    PercentNotEmpty,
    Sum,
    Average,
    Median,
    Min,
    Max,
    Range,
    EarliestDate,
    LatestDate,
    DateRange,
    Checked,
    Unchecked,
    PercentChecked,
    PercentUnchecked,
}

pub(crate) enum RollupResult {
    List,
    Date,
    Number,
}

/// What a property's values are, for the functions that need numbers, dates or checkboxes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Class {
    Number,
    Date,
    Checkbox,
    Other,
    /// A formula: its result type is only known when it runs.
    Any,
}

impl RollupFunction {
    /// Every function, in menu order.
    pub const ALL: [Self; 22] = [
        Self::ShowOriginal,
        Self::ShowUnique,
        Self::CountAll,
        Self::CountValues,
        Self::CountUnique,
        Self::CountEmpty,
        Self::CountNotEmpty,
        Self::PercentEmpty,
        Self::PercentNotEmpty,
        Self::Sum,
        Self::Average,
        Self::Median,
        Self::Min,
        Self::Max,
        Self::Range,
        Self::EarliestDate,
        Self::LatestDate,
        Self::DateRange,
        Self::Checked,
        Self::Unchecked,
        Self::PercentChecked,
        Self::PercentUnchecked,
    ];

    /// Whether the result is a number (counts, percents, sums…), which tables align to the end.
    #[must_use]
    pub fn gives_number(self) -> bool {
        matches!(self.result(), RollupResult::Number)
    }

    /// The function's stored name (`sum`, `show_original`…).
    #[must_use]
    pub fn as_str(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    fn fits(self, class: Class) -> bool {
        let needs = match self {
            Self::Sum | Self::Average | Self::Median | Self::Min | Self::Max | Self::Range => {
                Class::Number
            }
            Self::EarliestDate | Self::LatestDate | Self::DateRange => Class::Date,
            Self::Checked | Self::Unchecked | Self::PercentChecked | Self::PercentUnchecked => {
                Class::Checkbox
            }
            _ => return true,
        };
        class == needs || class == Class::Any
    }

    /// The class of this function's result.
    pub(crate) fn result(self) -> RollupResult {
        match self {
            Self::ShowOriginal | Self::ShowUnique => RollupResult::List,
            Self::EarliestDate | Self::LatestDate | Self::DateRange => RollupResult::Date,
            _ => RollupResult::Number,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RollupConfig {
    /// A relation property of the same database.
    pub relation_property_id: Id,
    /// A property of the relation's target database.
    pub target_property_id: Id,
    pub function: RollupFunction,
}

fn class_of(kind: &PropertyKind) -> Class {
    match kind {
        PropertyKind::Number(_) | PropertyKind::UniqueId(_) => Class::Number,
        PropertyKind::Date(_) | PropertyKind::CreatedTime(_) | PropertyKind::LastEditedTime(_) => {
            Class::Date
        }
        PropertyKind::Checkbox => Class::Checkbox,
        PropertyKind::Rollup(config) => match config.function.result() {
            RollupResult::List => Class::Other,
            RollupResult::Date => Class::Date,
            RollupResult::Number => Class::Number,
        },
        other if other.property_type().as_str() == "formula" => Class::Any,
        _ => Class::Other,
    }
}

/// The functions that fit a rollup over a property of `kind`, in menu order: what an
/// add-rollup menu offers. A formula fits all, since its result type shows only when it runs.
#[must_use]
pub fn fitting(kind: &PropertyKind) -> Vec<RollupFunction> {
    let class = class_of(kind);
    RollupFunction::ALL
        .into_iter()
        .filter(|function| function.fits(class))
        .collect()
}

/// The config of a rollup form's three fields: the relation's id, the target property's id
/// and the function's name (`sum`…); check it with [`check`].
pub fn from_parts(relation: &str, target: &str, function: &str) -> Option<RollupConfig> {
    Some(RollupConfig {
        relation_property_id: relation.trim().parse().ok()?,
        target_property_id: target.trim().parse().ok()?,
        function: serde_json::from_value(Value::String(function.trim().to_owned())).ok()?,
    })
}

/// One value of a related page, as the functions see it.
#[derive(Clone, Debug)]
enum Item {
    Text(String),
    Number(f64),
    /// ISO start and end, as stored.
    Date(String, Option<String>),
    Checked,
}

impl Item {
    fn text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Number(number) => number_text(*number),
            Self::Date(start, Some(end)) => format!("{start}/{end}"),
            Self::Date(start, None) => start.clone(),
            Self::Checked => "true".to_owned(),
        }
    }
}

fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

/// The target database of a rollup: its properties and its rows by id, with their computed
/// values, and the rows their relation cells link to.
pub struct RollupTarget<'a> {
    pub properties: &'a [Property],
    pub rows: &'a HashMap<String, DatabaseRow>,
    pub related_pages: &'a BTreeMap<String, RelatedPage>,
}

/// Checks a rollup config of a property of `database_id`: the relation is a relation property
/// of the database, the target property exists in its target and fits the function, and a
/// rollup over a rollup goes one level deep only. `properties_of` reads another database's
/// properties (empty for an unknown one).
pub fn check(
    database_id: Id,
    properties: &[Property],
    config: &RollupConfig,
    properties_of: impl Fn(Id) -> Vec<Property>,
) -> Result<(), DatabaseError> {
    let Some(PropertyKind::Relation(relation)) = properties
        .iter()
        .find(|property| property.id == config.relation_property_id)
        .map(|property| &property.kind)
    else {
        return Err(DatabaseError::invalid("config.relation_property_id"));
    };
    let targets = if relation.database_id == database_id {
        properties.to_vec()
    } else {
        properties_of(relation.database_id)
    };
    let target = targets
        .iter()
        .find(|property| property.id == config.target_property_id)
        .ok_or_else(|| DatabaseError::invalid("config.target_property_id"))?;
    if !config.function.fits(class_of(&target.kind)) {
        return Err(DatabaseError::invalid("config.function"));
    }
    if let PropertyKind::Rollup(inner) = &target.kind {
        let Some(PropertyKind::Relation(inner_relation)) = targets
            .iter()
            .find(|property| property.id == inner.relation_property_id)
            .map(|property| &property.kind)
        else {
            return Ok(());
        };
        let deeper = properties_of(inner_relation.database_id);
        if deeper.iter().any(|property| {
            property.id == inner.target_property_id
                && matches!(property.kind, PropertyKind::Rollup(_))
        }) {
            return Err(DatabaseError::invalid("config.target_property_id"));
        }
    }
    Ok(())
}

/// Puts the rollup values of `rows` into their `values`. The relation values are already there.
pub(crate) fn fill(
    properties: &[Property],
    rows: &mut [DatabaseRow],
    targets: &HashMap<Id, RollupTarget<'_>>,
    people: &HashMap<Id, Member>,
) {
    for property in properties {
        let PropertyKind::Rollup(config) = &property.kind else {
            continue;
        };
        let Some(PropertyKind::Relation(relation)) = properties
            .iter()
            .find(|candidate| candidate.id == config.relation_property_id)
            .map(|candidate| &candidate.kind)
        else {
            continue;
        };
        let Some(target) = targets.get(&relation.database_id) else {
            continue;
        };
        let Some(target_property) = target
            .properties
            .iter()
            .find(|candidate| candidate.id == config.target_property_id)
        else {
            continue;
        };
        let relation_key = config.relation_property_id.to_string();
        let key = property.id.to_string();
        for row in rows.iter_mut() {
            let pages: Vec<Vec<Item>> = row
                .values
                .get(&relation_key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|id| target.rows.get(id))
                .map(|page| items(target_property, page, target.related_pages, people))
                .collect();
            match compute(config.function, &pages) {
                Some(value) => row.values.insert(key.clone(), value),
                None => row.values.remove(&key),
            };
        }
    }
}

fn moment(time: TimestampMillis) -> Item {
    Item::Date(time.to_string(), None)
}

/// The values of `property` on one related page.
fn items(
    property: &Property,
    page: &DatabaseRow,
    related_pages: &BTreeMap<String, RelatedPage>,
    people: &HashMap<Id, Member>,
) -> Vec<Item> {
    let name = |id: &Id| {
        people
            .get(id)
            .map(|member| member.name.clone())
            .unwrap_or_default()
    };
    let text = |text: String| (!text.is_empty()).then_some(Item::Text(text));
    let raw = page.values.get(&property.id.to_string());
    match &property.kind {
        PropertyKind::Title => text(page.title.clone()).into_iter().collect(),
        PropertyKind::CreatedTime(_) => vec![moment(page.created_at)],
        PropertyKind::LastEditedTime(_) => vec![moment(page.updated_at)],
        PropertyKind::CreatedBy => text(name(&page.created_by)).into_iter().collect(),
        PropertyKind::LastEditedBy => text(name(&page.updated_by)).into_iter().collect(),
        PropertyKind::Relation(_) => raw
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|id| related_pages.get(id))
            .filter_map(|related| text(related.title.clone()))
            .collect(),
        kind => {
            let Some(raw) = raw else {
                return Vec::new();
            };
            match parse_value(kind, raw) {
                Ok(Some(CellValue::Text(value) | CellValue::Url(value))) => {
                    text(value).into_iter().collect()
                }
                Ok(Some(CellValue::Number(number))) => vec![Item::Number(number)],
                Ok(Some(CellValue::Choices(ids))) => ids
                    .iter()
                    .filter_map(|id| text(display_text(kind, &CellValue::Choice(id.clone()))))
                    .collect(),
                Ok(Some(CellValue::People(ids))) => {
                    ids.iter().filter_map(|id| text(name(id))).collect()
                }
                Ok(Some(CellValue::Date(date))) => vec![Item::Date(
                    date.start.as_str().to_owned(),
                    date.end.as_ref().map(|end| end.as_str().to_owned()),
                )],
                Ok(Some(CellValue::Checked)) => vec![Item::Checked],
                Ok(Some(value)) => text(display_text(kind, &value)).into_iter().collect(),
                Ok(None) => Vec::new(),
                // Computed values (rollups, formulas) have their own shapes.
                Err(()) if matches!(kind, PropertyKind::Rollup(_) | PropertyKind::Formula(_)) => {
                    json_items(raw)
                }
                // A stored value that does not fit its property counts as empty.
                Err(()) => Vec::new(),
            }
        }
    }
}

/// Items of a computed value: a number, a text, a boolean, a date value or a list of these.
fn json_items(raw: &Value) -> Vec<Item> {
    match raw {
        Value::Number(number) => number.as_f64().map(Item::Number).into_iter().collect(),
        Value::String(text) if !text.is_empty() => vec![Item::Text(text.clone())],
        Value::Bool(true) => vec![Item::Checked],
        Value::Array(list) => list.iter().flat_map(json_items).collect(),
        Value::Object(object) => match object.get("start").and_then(Value::as_str) {
            Some(start) => vec![Item::Date(
                start.to_owned(),
                object.get("end").and_then(Value::as_str).map(str::to_owned),
            )],
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn date_json(start: &str, end: Option<&str>) -> Value {
    // A range of a day and a moment is shown as days.
    let (start, end) = match end {
        Some(end) if start.len() != end.len() => (
            &start[..10.min(start.len())],
            Some(&end[..10.min(end.len())]),
        ),
        _ => (start, end),
    };
    json!({ "start": start, "end": end })
}

/// The result of `function` over the items of each related page; `None` is empty.
fn compute(function: RollupFunction, pages: &[Vec<Item>]) -> Option<Value> {
    use RollupFunction as F;
    let all = || pages.iter().flatten();
    let count = |n: usize| Some(json!(n));
    let ratio = |n: usize| {
        Some(json!(if pages.is_empty() {
            0.0
        } else {
            n as f64 / pages.len() as f64
        }))
    };
    let empty = pages.iter().filter(|items| items.is_empty()).count();
    let checked = pages
        .iter()
        .filter(|items| items.iter().any(|item| matches!(item, Item::Checked)))
        .count();
    let mut numbers: Vec<f64> = all()
        .filter_map(|item| match item {
            Item::Number(number) if number.is_finite() => Some(*number),
            _ => None,
        })
        .collect();
    numbers.sort_by(f64::total_cmp);
    let starts = || {
        all().filter_map(|item| match item {
            Item::Date(start, _) => Some(start.as_str()),
            _ => None,
        })
    };
    let ends = || {
        all().filter_map(|item| match item {
            Item::Date(start, end) => Some(end.as_deref().unwrap_or(start)),
            _ => None,
        })
    };
    match function {
        F::ShowOriginal | F::ShowUnique => {
            let mut seen = HashSet::new();
            let texts: Vec<String> = all()
                .map(Item::text)
                .filter(|text| function == F::ShowOriginal || seen.insert(text.clone()))
                .collect();
            (!texts.is_empty()).then(|| json!(texts))
        }
        F::CountAll => count(pages.len()),
        F::CountValues => count(all().count()),
        F::CountUnique => count(all().map(Item::text).collect::<HashSet<_>>().len()),
        F::CountEmpty => count(empty),
        F::CountNotEmpty => count(pages.len() - empty),
        F::PercentEmpty => ratio(empty),
        F::PercentNotEmpty => ratio(pages.len() - empty),
        // `Iterator::sum` of no floats is -0.0.
        F::Sum => Some(json!(
            numbers.iter().fold(0.0, |total, number| total + number)
        )),
        F::Average => {
            (!numbers.is_empty()).then(|| json!(numbers.iter().sum::<f64>() / numbers.len() as f64))
        }
        F::Median => (!numbers.is_empty()).then(|| {
            let middle = numbers.len() / 2;
            json!(if numbers.len().is_multiple_of(2) {
                (numbers[middle - 1] + numbers[middle]) / 2.0
            } else {
                numbers[middle]
            })
        }),
        F::Min => numbers.first().map(|number| json!(number)),
        F::Max => numbers.last().map(|number| json!(number)),
        F::Range => numbers
            .first()
            .zip(numbers.last())
            .map(|(min, max)| json!(max - min)),
        F::EarliestDate => starts().min().map(|start| date_json(start, None)),
        F::LatestDate => ends().max().map(|end| date_json(end, None)),
        F::DateRange => starts()
            .min()
            .zip(ends().max())
            .map(|(start, end)| date_json(start, (end != start).then_some(end))),
        F::Checked => count(checked),
        F::Unchecked => count(pages.len() - checked),
        F::PercentChecked => ratio(checked),
        F::PercentUnchecked => ratio(pages.len() - checked),
    }
}

impl RollupFunction {
    /// A share of the related pages (`percent_checked`…), shown as a percent.
    fn is_percent(self) -> bool {
        matches!(
            self,
            Self::PercentEmpty
                | Self::PercentNotEmpty
                | Self::PercentChecked
                | Self::PercentUnchecked
        )
    }

    /// Gives a value in the unit of the property it reads (a sum of hours is hours); counts
    /// and shares do not.
    fn keeps_unit(self) -> bool {
        matches!(
            self,
            Self::Sum | Self::Average | Self::Median | Self::Min | Self::Max | Self::Range
        )
    }
}

/// How the number of a rollup over `target` shows: the target number's format for a sum, an
/// average, a median, a minimum, a maximum or a range; a percent for the share functions;
/// `None` (plainly) for counts and the rest.
#[must_use]
pub fn number_format(config: &RollupConfig, target: Option<&PropertyKind>) -> Option<NumberConfig> {
    if config.function.is_percent() {
        return Some(NumberConfig {
            format: NumberFormat::Percent,
            ..NumberConfig::default()
        });
    }
    match target {
        Some(PropertyKind::Number(number)) if config.function.keeps_unit() => Some(number.clone()),
        _ => None,
    }
}

/// [`number_format`] for each rollup of a database's `properties`, by rollup id, for
/// `cell_display`. `properties_of` reads another database's properties.
#[must_use]
pub fn number_formats(
    properties: &[Property],
    properties_of: impl Fn(Id) -> Vec<Property>,
) -> crate::NumberFormats {
    properties
        .iter()
        .filter_map(|property| {
            let PropertyKind::Rollup(config) = &property.kind else {
                return None;
            };
            let target = properties
                .iter()
                .find(|relation| relation.id == config.relation_property_id)
                .and_then(|relation| match &relation.kind {
                    PropertyKind::Relation(relation) => Some(relation.database_id),
                    _ => None,
                })
                .and_then(|database| {
                    properties_of(database)
                        .into_iter()
                        .find(|target| target.id == config.target_property_id)
                });
            let format = number_format(config, target.as_ref().map(|target| &target.kind))?;
            Some((property.id, format))
        })
        .collect()
}

/// A rollup result as text: numbers in `format` when given (a sum of hours as `16 h`), percent
/// functions as `50%` (one decimal at most), other numbers as written; dates as ISO 8601
/// (`start/end` for a range), lists joined with ", ".
pub fn text(config: &RollupConfig, value: &Value, format: Option<&NumberConfig>) -> String {
    match value {
        Value::Number(number) => {
            let number = number.as_f64().unwrap_or_default();
            if config.function.is_percent() {
                format!("{}%", number_text((number * 1000.0).round() / 10.0))
            } else if let Some(format) = format {
                crate::numbers::format_number(number, format)
            } else {
                number_text(number)
            }
        }
        other => json_items(other)
            .iter()
            .map(Item::text)
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// A rollup's value as a cell shows it: like [`text`], with dates in the default date format
/// (`Nov 20, 2026`) rather than as stored, times in UTC. [`text`] keeps the stored form, for
/// exports.
#[must_use]
pub fn shown_text(config: &RollupConfig, value: &Value, format: Option<&NumberConfig>) -> String {
    let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::UTC);
    shown_text_in(config, value, format, &now)
}

/// [`shown_text`] with times in the zone of `now`.
pub(crate) fn shown_text_in(
    config: &RollupConfig,
    value: &Value,
    format: Option<&NumberConfig>,
    now: &jiff::Zoned,
) -> String {
    if value.is_number() {
        return text(config, value, format);
    }
    json_items(value)
        .iter()
        .map(|item| match item {
            Item::Date(start, end) => crate::display::stored_date_text(start, end.as_deref(), now),
            other => other.text(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod menu_tests {
    use super::*;
    use crate::PropertyType;

    #[test]
    fn shared_calculation_cases() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            function: RollupFunction,
            values: Vec<Value>,
            expected: Option<f64>,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!("../cases/rollup.json")).unwrap();
        assert_eq!(cases.len(), 32);
        for case in cases {
            let pages: Vec<_> = case.values.iter().map(json_items).collect();
            let result = compute(case.function, &pages);
            match (result, case.expected) {
                (Some(value), Some(expected)) => {
                    assert!(
                        (value.as_f64().unwrap() - expected).abs() < 1e-12,
                        "{}: {value} vs {expected}",
                        case.name
                    );
                }
                (None, None) => {}
                (got, expected) => panic!("{}: {got:?} vs {expected:?}", case.name),
            }
        }
    }

    #[test]
    fn only_fitting_functions_are_offered() {
        let kind = |t| PropertyKind::parse(t, None).unwrap();
        let number = fitting(&kind(PropertyType::Number));
        assert!(number.contains(&RollupFunction::Sum));
        assert!(!number.contains(&RollupFunction::EarliestDate));
        let date = fitting(&kind(PropertyType::Date));
        assert!(date.contains(&RollupFunction::EarliestDate));
        assert!(!date.contains(&RollupFunction::Sum));
        let text = fitting(&kind(PropertyType::Text));
        assert!(text.contains(&RollupFunction::ShowOriginal));
        assert!(!text.contains(&RollupFunction::Checked));
        assert_eq!(
            fitting(&kind(PropertyType::Formula)).len(),
            RollupFunction::ALL.len()
        );
    }

    #[test]
    fn rollup_numbers_keep_the_unit_they_add_up() {
        let hours = PropertyKind::Number(NumberConfig {
            unit: Some("h".to_owned()),
            ..NumberConfig::default()
        });
        let config = |function| RollupConfig {
            relation_property_id: Id::now_v7(),
            target_property_id: Id::now_v7(),
            function,
        };
        let sum = config(RollupFunction::Sum);
        let format = number_format(&sum, Some(&hours));
        assert_eq!(text(&sum, &json!(16), format.as_ref()), "16\u{2009}h");
        let count = config(RollupFunction::CountAll);
        assert_eq!(number_format(&count, Some(&hours)), None);
        assert_eq!(text(&count, &json!(3), None), "3");
        let share = config(RollupFunction::PercentChecked);
        let format = number_format(&share, Some(&PropertyKind::Checkbox));
        assert_eq!(format.map(|f| f.format), Some(NumberFormat::Percent));
        assert_eq!(text(&share, &json!(0.5), None), "50%");
        assert_eq!(number_format(&sum, Some(&PropertyKind::Text)), None);
    }

    #[test]
    fn a_rollup_comes_from_its_three_fields() {
        let (relation, target) = (Id::now_v7(), Id::now_v7());
        let config = from_parts(&relation.to_string(), &target.to_string(), "sum").unwrap();
        assert_eq!(config.relation_property_id, relation);
        assert_eq!(config.target_property_id, target);
        assert_eq!(config.function, RollupFunction::Sum);
        assert!(from_parts("", &target.to_string(), "sum").is_none());
        assert!(from_parts(&relation.to_string(), &target.to_string(), "total").is_none());
    }
}
