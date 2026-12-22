//! Row filters and sorts in memory. `cases/filter.json` and `cases/sort.json` pin the rules.
//!
//! Formulas and rollups filter and sort as their result type, relations by their pages' titles.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::str::FromStr;

use crate::Id;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::formula::FormulaType;
use crate::rollups::RollupResult;
use crate::{
    CellValue, DatabaseRow, DateConfig, DatePoint, FilterGroup, FilterNode, FilterOperator,
    FilterRule, GroupOp, Property, PropertyKind, RollupFunction, RowSearch, SortDirection,
    StatusGroup, ViewSort, parse_value,
};

/// Who reads, and when and where: `"me"` is `user_id`, relative dates count from `now`, and
/// times count as their day in `time_zone`.
pub struct QueryContext {
    pub user_id: Id,
    pub now: Timestamp,
    pub time_zone: TimeZone,
    /// Workspace members by id: their display names, which person sorts compare.
    pub members: HashMap<Id, String>,
    /// Titles of the pages that relation values link to, by page id: text rules on a relation
    /// match them.
    pub related: HashMap<String, String>,
}

/// The rows a view shows while row `kept` is being filled in: `shown` (already filtered and
/// sorted), with `kept` added at the end when the filter hides it. A new row stays in sight
/// while it is written; once it is left, a plain [`query_rows`] decides again.
#[must_use]
pub fn with_kept(
    mut shown: Vec<DatabaseRow>,
    all: &[DatabaseRow],
    kept: Option<Id>,
) -> Vec<DatabaseRow> {
    if let Some(kept) = kept
        && !shown.iter().any(|row| row.id == kept)
        && let Some(row) = all.iter().find(|row| row.id == kept)
    {
        shown.push(row.clone());
    }
    shown
}

/// The rows that pass `filter`, ordered by `sorts`.
#[must_use]
pub fn query_rows(
    rows: Vec<DatabaseRow>,
    properties: &[Property],
    filter: &FilterGroup,
    sorts: &[ViewSort],
    ctx: &QueryContext,
) -> Vec<DatabaseRow> {
    ordered_rows(rows, properties, filter, sorts, ctx)
        .into_iter()
        .map(|(_, row)| row)
        .collect()
}

/// A page of a database query, optionally restricted to specific rows.
#[derive(Clone, Copy)]
pub struct PageRequest<'a> {
    pub database_id: Id,
    pub row_ids: Option<&'a [Id]>,
    pub limit: usize,
    /// The previous page's `next_cursor`, or `None` for the first page.
    pub cursor: Option<&'a str>,
    /// Only the filtered rows this search finds. A cursor belongs to its search.
    pub search: Option<RowSearch<'a>>,
}

#[derive(Debug)]
pub struct RowPage {
    pub rows: Vec<DatabaseRow>,
    /// All matches on this read, including earlier pages.
    pub count: usize,
    pub next_cursor: Option<String>,
}

/// One page in [`query_rows`] order, starting strictly after the previous page's last
/// sort keys, position and id. Inserting or deleting earlier rows keeps the boundary
/// in place. A row whose own sort key changes can move across that boundary.
/// A malformed, mismatched or oversized cursor (over 1 MiB) returns an error.
pub fn query_page(
    mut rows: Vec<DatabaseRow>,
    properties: &[Property],
    filter: &FilterGroup,
    sorts: &[ViewSort],
    ctx: &QueryContext,
    page: PageRequest<'_>,
) -> Result<RowPage, &'static str> {
    const INVALID: &str = "Invalid cursor. Run the query again without a cursor.";
    // Keep full sort keys, even for long text. A truncated key would change the ordering.
    const MAX_CURSOR_BYTES: usize = 1 << 20;
    let search = page.search.filter(|search| !search.needle().is_empty());
    let searched = search.map(|search| {
        let columns: Vec<_> = search.columns.iter().map(|p| p.id).collect();
        (search.needle(), columns)
    });
    let tag = |key: &RowKey| {
        let schema: Vec<_> = sorts
            .iter()
            .map(|sort| {
                properties
                    .iter()
                    .find(|p| p.id == sort.property_id)
                    .map(|p| (p.kind.property_type(), p.kind.config_json()))
            })
            .collect();
        crate::value_tag(Some(&json!([
            page.database_id,
            page.row_ids,
            ctx.user_id,
            ctx.time_zone.iana_name(),
            ctx.time_zone
                .to_fixed_offset()
                .ok()
                .map(|offset| offset.seconds()),
            filter,
            sorts,
            schema,
            searched,
            key,
        ])))
    };
    let after = if let Some(cursor) = page.cursor {
        if cursor.len() > MAX_CURSOR_BYTES {
            return Err(INVALID);
        }
        let bytes = URL_SAFE_NO_PAD.decode(cursor).map_err(|_| INVALID)?;
        let (stored, key): (String, RowKey) =
            serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if key.values.len() != sorts.len() || stored != tag(&key) {
            return Err(INVALID);
        }
        Some(key)
    } else {
        None
    };
    if let Some(ids) = page.row_ids {
        rows.retain(|row| ids.contains(&row.id));
    }
    let mut ordered = ordered_rows(rows, properties, filter, sorts, ctx);
    if let Some(search) = search {
        let found = search.matcher();
        ordered.retain(|(_, row)| found(row));
    }
    let count = ordered.len();
    let start = after.map_or(0, |key| {
        ordered.partition_point(|(row, _)| !row.compare(&key, sorts).is_gt())
    });
    let end = start.saturating_add(page.limit.max(1)).min(count);
    let next_cursor = if end < count {
        let key = &ordered[end - 1].0;
        let token = URL_SAFE_NO_PAD.encode(json!([tag(key), key]).to_string());
        if token.len() > MAX_CURSOR_BYTES {
            return Err("The cursor is too large. Sort by shorter values.");
        }
        Some(token)
    } else {
        None
    };
    let rows = ordered
        .into_iter()
        .skip(start)
        .take(end - start)
        .map(|(_, row)| row)
        .collect();
    Ok(RowPage {
        rows,
        count,
        next_cursor,
    })
}

fn ordered_rows(
    rows: Vec<DatabaseRow>,
    properties: &[Property],
    filter: &FilterGroup,
    sorts: &[ViewSort],
    ctx: &QueryContext,
) -> Vec<(RowKey, DatabaseRow)> {
    let by_id: HashMap<Id, &Property> = properties
        .iter()
        .map(|property| (property.id, property))
        .collect();
    let active: Vec<_> = sorts
        .iter()
        .map(|sort| by_id.get(&sort.property_id))
        .collect();
    let mut ordered: Vec<_> = rows
        .into_iter()
        .filter(|row| matches_filter(row, filter, &by_id, ctx) != Some(false))
        .map(|row| {
            let values = active
                .iter()
                .map(|p| p.and_then(|p| sort_key(&row, p, ctx)))
                .collect();
            (
                RowKey {
                    values,
                    position: row.position,
                    id: row.id,
                },
                row,
            )
        })
        .collect();
    ordered.sort_by(|(a, _), (b, _)| a.compare(b, sorts));
    ordered
}

/// A day or a time of a date value.
#[derive(Clone, Copy)]
enum Point {
    Day(Date),
    Moment(Timestamp),
}

impl Point {
    fn parse(point: &DatePoint) -> Option<Self> {
        match point {
            DatePoint::Day(day) => Date::from_str(day).ok().map(Self::Day),
            DatePoint::Moment(moment) => Timestamp::from_str(moment).ok().map(Self::Moment),
        }
    }

    fn from_millis(millis: i64) -> Option<Self> {
        Timestamp::from_millisecond(millis).ok().map(Self::Moment)
    }

    /// The viewer's calendar day of the point.
    fn day(self, time_zone: &TimeZone) -> Date {
        match self {
            Self::Day(day) => day,
            Self::Moment(moment) => moment.to_zoned(time_zone.clone()).date(),
        }
    }

    /// Milliseconds since the epoch; a day counts from its local midnight.
    fn millis(self, time_zone: &TimeZone) -> Option<i64> {
        match self {
            Self::Moment(moment) => Some(moment.as_millisecond()),
            Self::Day(day) => day
                .to_zoned(time_zone.clone())
                .ok()
                .map(|zoned| zoned.timestamp().as_millisecond()),
        }
    }
}

/// How a property filters and sorts. Computed types follow their result, as `formulaBase` and
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Text,
    Number,
    Choice,
    /// Multi-select options or people: `contains` any of the rule's ids.
    Many,
    Checkbox,
    Date,
    /// Related pages: text rules match their titles; they do not sort.
    Pages,
    /// Files and buttons: only the empty rules filter them.
    Inert,
}

fn class_of(kind: &PropertyKind) -> Class {
    match kind {
        PropertyKind::Title
        | PropertyKind::Text
        | PropertyKind::Url
        | PropertyKind::Email
        | PropertyKind::Phone => Class::Text,
        PropertyKind::Number(_) | PropertyKind::UniqueId(_) => Class::Number,
        PropertyKind::Select(_) | PropertyKind::Status(_) => Class::Choice,
        PropertyKind::MultiSelect(_)
        | PropertyKind::Person
        | PropertyKind::CreatedBy
        | PropertyKind::LastEditedBy => Class::Many,
        PropertyKind::Checkbox => Class::Checkbox,
        PropertyKind::Date(_) | PropertyKind::CreatedTime(_) | PropertyKind::LastEditedTime(_) => {
            Class::Date
        }
        PropertyKind::Relation(_) | PropertyKind::Reference(_) => Class::Pages,
        PropertyKind::Files | PropertyKind::Button(_) => Class::Inert,
        PropertyKind::Formula(config) => formula_class(&config.result_type),
        PropertyKind::Rollup(config) => match config.function.result() {
            RollupResult::List => Class::Text,
            RollupResult::Date => Class::Date,
            RollupResult::Number => Class::Number,
        },
    }
}

fn formula_class(result: &FormulaType) -> Class {
    match result {
        FormulaType::Number => Class::Number,
        FormulaType::Boolean => Class::Checkbox,
        FormulaType::Date => Class::Date,
        FormulaType::Person => Class::Many,
        FormulaType::Page => Class::Pages,
        FormulaType::List(item) if **item == FormulaType::Person => Class::Many,
        FormulaType::List(item) if **item == FormulaType::Page => Class::Pages,
        FormulaType::Text | FormulaType::Unknown | FormulaType::List(_) => Class::Text,
    }
}

/// The non-empty value a row shows for a property, as `cellOf` and `parseValue` in `values.ts`.
enum Cell {
    /// Title, text, URL, email, phone, and text results.
    Text(String),
    Number(f64),
    Choice(String),
    Choices(Vec<String>),
    People(Vec<Id>),
    Date(Point, Option<Point>),
    Checked,
    Pages(Vec<String>),
    Files(usize),
}

fn cell_of(row: &DatabaseRow, property: &Property) -> Option<Cell> {
    let raw = row.values.get(&property.id.to_string());
    let stored = || raw.and_then(|raw| parse_value(&property.kind, raw).ok().flatten());
    let moment = |millis: i64| Point::from_millis(millis).map(|point| Cell::Date(point, None));
    match &property.kind {
        PropertyKind::Title => (!row.title.is_empty()).then(|| Cell::Text(row.title.clone())),
        PropertyKind::CreatedTime(_) => moment(row.created_at.as_millis()),
        PropertyKind::LastEditedTime(_) => moment(row.updated_at.as_millis()),
        PropertyKind::CreatedBy => Some(Cell::People(vec![row.created_by])),
        PropertyKind::LastEditedBy => Some(Cell::People(vec![row.updated_by])),
        PropertyKind::Status(options) => stored().and_then(from_value).or_else(|| {
            options
                .iter()
                .find(|option| option.group == StatusGroup::Todo)
                .map(|option| Cell::Choice(option.id.clone()))
        }),
        PropertyKind::Button(_) => None,
        PropertyKind::Formula(config) => raw.and_then(|raw| formula_cell(&config.result_type, raw)),
        PropertyKind::Rollup(config) => raw.and_then(|raw| rollup_cell(config.function, raw)),
        PropertyKind::Text
        | PropertyKind::Number(_)
        | PropertyKind::Select(_)
        | PropertyKind::MultiSelect(_)
        | PropertyKind::Date(_)
        | PropertyKind::Person
        | PropertyKind::Checkbox
        | PropertyKind::Url
        | PropertyKind::Email
        | PropertyKind::Phone
        | PropertyKind::Files
        | PropertyKind::UniqueId(_)
        | PropertyKind::Relation(_)
        | PropertyKind::Reference(_) => stored().and_then(from_value),
    }
}

fn from_value(value: CellValue) -> Option<Cell> {
    Some(match value {
        CellValue::Text(text) | CellValue::Url(text) => Cell::Text(text),
        CellValue::Number(number) => Cell::Number(number),
        #[allow(clippy::cast_precision_loss, reason = "unique IDs stay far below 2^53")]
        CellValue::UniqueId(number) => Cell::Number(number as f64),
        CellValue::Choice(id) => Cell::Choice(id),
        CellValue::Choices(ids) => Cell::Choices(ids),
        CellValue::People(ids) => Cell::People(ids),
        CellValue::Checked => Cell::Checked,
        CellValue::Date(date) => Cell::Date(
            Point::parse(&date.start)?,
            date.end.as_ref().and_then(Point::parse),
        ),
        CellValue::Pages(ids) => Cell::Pages(ids.iter().map(Id::to_string).collect()),
        CellValue::Files(files) => Cell::Files(files.len()),
    })
}

/// A formula result as its base type reads it (`formulaRaw` of `formula/values.ts`): one person
/// or page is a list of one, and other lists read as their items' text. An error is empty.
fn formula_cell(result: &FormulaType, raw: &Value) -> Option<Cell> {
    let one_or_many = |raw: &Value| -> Vec<String> {
        match raw {
            Value::String(id) => vec![id.clone()],
            Value::Array(items) => items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        }
    };
    match formula_class(result) {
        Class::Number => raw
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Cell::Number),
        Class::Checkbox => (raw == &Value::Bool(true)).then_some(Cell::Checked),
        Class::Date => parse_value(&PropertyKind::Date(DateConfig::default()), raw)
            .ok()
            .flatten()
            .and_then(from_value),
        Class::Many => {
            let ids: Vec<Id> = one_or_many(raw)
                .iter()
                .filter_map(|id| id.parse().ok())
                .collect();
            (!ids.is_empty()).then_some(Cell::People(ids))
        }
        Class::Pages => {
            let ids = one_or_many(raw);
            (!ids.is_empty()).then_some(Cell::Pages(ids))
        }
        _ => {
            let text = match (result, raw) {
                (FormulaType::Text, Value::String(text)) => text.clone(),
                (FormulaType::Text, _) => String::new(),
                _ => item_text(raw),
            };
            (!text.is_empty()).then_some(Cell::Text(text))
        }
    }
}

/// `itemText` of `formula/values.ts`.
fn item_text(raw: &Value) -> String {
    match raw {
        Value::Array(items) => items
            .iter()
            .map(item_text)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(object) => match (object.get("start"), object.get("end")) {
            (Some(Value::String(start)), Some(Value::String(end))) => format!("{start} → {end}"),
            (Some(Value::String(start)), _) => start.clone(),
            _ => String::new(),
        },
        Value::String(text) => text.clone(),
        Value::Number(number) => number.as_f64().map_or_else(String::new, |n| n.to_string()),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => String::new(),
    }
}

/// A rollup result: a list reads as its texts joined with ", ", the others as a number or date.
fn rollup_cell(function: RollupFunction, raw: &Value) -> Option<Cell> {
    match function.result() {
        RollupResult::List => {
            let items: Vec<&str> = raw
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .filter(|item| !item.is_empty())
                .collect();
            (!items.is_empty()).then(|| Cell::Text(items.join(", ")))
        }
        RollupResult::Date => parse_value(&PropertyKind::Date(DateConfig::default()), raw)
            .ok()
            .flatten()
            .and_then(from_value),
        RollupResult::Number => raw
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Cell::Number),
    }
}

/// Whether `row` passes `group`: an `and` group needs every child, an `or` group one.
/// `None` when the group asks nothing, and then it does not count in the group around it: it
/// is empty, or all its rules are half-made (see [`matches_rule`]) or on a property that is
/// not in `properties`. A filter that asks nothing matches every row.
fn matches_filter(
    row: &DatabaseRow,
    group: &FilterGroup,
    properties: &HashMap<Id, &Property>,
    ctx: &QueryContext,
) -> Option<bool> {
    let mut answers = group
        .children
        .iter()
        .filter_map(|child| match child {
            FilterNode::Group(group) => matches_filter(row, group, properties, ctx),
            FilterNode::Rule(rule) => {
                matches_rule(row, rule, properties.get(&rule.property_id)?, ctx)
            }
        })
        .peekable();
    answers.peek()?;
    Some(match group.op {
        GroupOp::And => answers.all(|passes| passes),
        GroupOp::Or => answers.any(|passes| passes),
    })
}

/// `matches` of `filter.ts`, except that a rule without a value (`null`, `""`, `[]`) asks
/// nothing (`None`), so it does not turn an `or` group into "every row". Text compares ignore case, and dates compare the viewer's local days (a range by its start,
/// except `is`, which matches a day inside the range).
fn matches_rule(
    row: &DatabaseRow,
    rule: &FilterRule,
    property: &Property,
    ctx: &QueryContext,
) -> Option<bool> {
    use FilterOperator as Op;
    // Older views could store any rollup operator, even for the wrong result type.
    if matches!(property.kind, PropertyKind::Rollup(_))
        && crate::filter_value_kind(property.kind.filter_type(), rule.operator).is_none()
    {
        return Some(false);
    }
    let cell = cell_of(row, property);
    match rule.operator {
        Op::IsEmpty => return Some(cell.is_none()),
        Op::IsNotEmpty => return Some(cell.is_some()),
        _ => {}
    }
    let value = &rule.value;
    if matches!(value, Value::Null)
        || value.as_str() == Some("")
        || value.as_array().is_some_and(Vec::is_empty)
    {
        return None;
    }
    Some(match class_of(&property.kind) {
        Class::Text | Class::Pages => value.as_str().is_some_and(|needle| {
            let text = match &cell {
                Some(Cell::Text(text)) => text.clone(),
                Some(Cell::Pages(ids)) => ids
                    .iter()
                    .filter_map(|id| ctx.related.get(id))
                    .map(|title| if title.is_empty() { "Untitled" } else { title })
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            match_text(&text, rule.operator, needle)
        }),
        Class::Number => value.as_f64().is_some_and(|target| {
            let number = match cell {
                Some(Cell::Number(number)) => Some(number),
                _ => None,
            };
            match_number(number, rule.operator, target)
        }),
        Class::Choice => {
            let ids = id_list(value, ctx);
            let hit = matches!(&cell, Some(Cell::Choice(id)) if ids.contains(id));
            if rule.operator == Op::IsNot {
                !hit
            } else {
                hit
            }
        }
        Class::Many => {
            let ids = id_list(value, ctx);
            let hit = match &cell {
                Some(Cell::Choices(held)) => held.iter().any(|id| ids.contains(id)),
                Some(Cell::People(held)) => held.iter().any(|id| ids.contains(&id.to_string())),
                _ => false,
            };
            if matches!(rule.operator, Op::NotContains | Op::IsNot) {
                !hit
            } else {
                hit
            }
        }
        Class::Checkbox => value
            .as_bool()
            .is_some_and(|ticked| cell.is_some() == ticked),
        Class::Date => match value.as_str().and_then(|text| rule_day(text, ctx)) {
            None => false,
            Some(target) => match_date(cell.as_ref(), rule.operator, target, ctx),
        },
        Class::Inert => return None,
    })
}

fn match_text(text: &str, operator: FilterOperator, needle: &str) -> bool {
    let text = text.to_lowercase();
    let needle = needle.to_lowercase();
    match operator {
        FilterOperator::Equals => text == needle,
        FilterOperator::NotEquals => text != needle,
        FilterOperator::Contains => text.contains(&needle),
        FilterOperator::NotContains => !text.contains(&needle),
        FilterOperator::StartsWith => text.starts_with(&needle),
        FilterOperator::EndsWith => text.ends_with(&needle),
        _ => true,
    }
}

/// An empty number fails every comparison except `!=`.
#[allow(clippy::float_cmp, reason = "`=` compares as `filter.ts` does")]
fn match_number(number: Option<f64>, operator: FilterOperator, target: f64) -> bool {
    let Some(number) = number else {
        return operator == FilterOperator::Ne;
    };
    match operator {
        FilterOperator::Eq => number == target,
        FilterOperator::Ne => number != target,
        FilterOperator::Gt => number > target,
        FilterOperator::Lt => number < target,
        FilterOperator::Ge => number >= target,
        FilterOperator::Le => number <= target,
        _ => true,
    }
}

fn match_date(
    cell: Option<&Cell>,
    operator: FilterOperator,
    target: Date,
    ctx: &QueryContext,
) -> bool {
    let Some(Cell::Date(start, end)) = cell else {
        return false;
    };
    let start_day = start.day(&ctx.time_zone);
    match operator {
        FilterOperator::Is => {
            let end_day = end.map_or(start_day, |end| end.day(&ctx.time_zone));
            start_day <= target && target <= end_day
        }
        FilterOperator::Before => start_day < target,
        FilterOperator::After => start_day > target,
        FilterOperator::OnOrBefore => start_day <= target,
        FilterOperator::OnOrAfter => start_day >= target,
        _ => true,
    }
}

/// The local day a rule names: a relative name counted from `ctx.now`, or a date or a time.
fn rule_day(value: &str, ctx: &QueryContext) -> Option<Date> {
    let today = || ctx.now.to_zoned(ctx.time_zone.clone()).date();
    // `checked_add` of months clamps to the month's last day (Jan 31 + 1 month = Feb 28).
    let shifted = |span: jiff::Span| today().checked_add(span).ok();
    match value {
        "today" => Some(today()),
        "tomorrow" => shifted(1.day()),
        "yesterday" => shifted((-1).days()),
        "one_week_ago" => shifted((-7).days()),
        "one_week_from_now" => shifted(7.days()),
        "one_month_ago" => shifted((-1).months()),
        "one_month_from_now" => shifted(1.month()),
        _ => DatePoint::parse(value)
            .as_ref()
            .and_then(Point::parse)
            .map(|point| point.day(&ctx.time_zone)),
    }
}

/// Option or user ids of a rule, with `"me"` (alone or in the list) as the viewer.
fn id_list(value: &Value, ctx: &QueryContext) -> Vec<String> {
    let id = |item: &Value| {
        item.as_str().map(|id| {
            if id == "me" {
                ctx.user_id.to_string()
            } else {
                id.to_owned()
            }
        })
    };
    match value.as_array() {
        Some(items) => items.iter().filter_map(id).collect(),
        None => id(value).into_iter().collect(),
    }
}

/// A sort key; `None` (an empty value) sorts last in both directions.
#[derive(Serialize, Deserialize)]
enum SortKey {
    Number(f64),
    Text(String),
    /// Option positions of a multi-select, compared item by item.
    Order(Vec<usize>),
}

/// `sortRows` of `sort.ts`: empty values last in both directions, options by their order in the
/// config, people by display name, unticked checkboxes before ticked ones, dates by their start,
/// files by their count; relations do not sort.
/// Ties fall back to the manual order (`position`, then `id`). Sorts on unknown properties are
/// skipped.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RowKey {
    values: Vec<Option<SortKey>>,
    position: i64,
    id: Id,
}

impl RowKey {
    fn compare(&self, other: &Self, sorts: &[ViewSort]) -> Ordering {
        for ((left_key, right_key), sort) in self.values.iter().zip(&other.values).zip(sorts) {
            let order = match (left_key, right_key) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => return Ordering::Greater,
                (Some(_), None) => return Ordering::Less,
                (Some(left_key), Some(right_key)) => compare_keys(left_key, right_key),
            };
            if order != Ordering::Equal {
                return if sort.direction == SortDirection::Desc {
                    order.reverse()
                } else {
                    order
                };
            }
        }
        self.position
            .cmp(&other.position)
            .then_with(|| self.id.cmp(&other.id))
    }
}

fn sort_key(row: &DatabaseRow, property: &Property, ctx: &QueryContext) -> Option<SortKey> {
    let cell = cell_of(row, property);
    match (class_of(&property.kind), cell) {
        (Class::Checkbox, cell) => Some(SortKey::Number(if cell.is_some() { 1.0 } else { 0.0 })),
        (Class::Pages | Class::Inert, Some(Cell::Files(count))) =>
        {
            #[allow(clippy::cast_precision_loss, reason = "at most 20 files")]
            Some(SortKey::Number(count as f64))
        }
        (Class::Pages | Class::Inert, _) | (_, None) => None,
        (_, Some(Cell::Text(text))) => Some(SortKey::Text(text)),
        (_, Some(Cell::Number(number))) => Some(SortKey::Number(number)),
        (_, Some(Cell::People(ids))) => {
            let names: Vec<&str> = ids
                .iter()
                .filter_map(|id| ctx.members.get(id).map(String::as_str))
                .filter(|name| !name.is_empty())
                .collect();
            (!names.is_empty()).then(|| SortKey::Text(names.join(", ")))
        }
        (_, Some(Cell::Choice(id))) => {
            option_position(&property.kind, &id).map(|at| SortKey::Number(at as f64))
        }
        (_, Some(Cell::Choices(ids))) => {
            let order: Vec<usize> = ids
                .iter()
                .filter_map(|id| option_position(&property.kind, id))
                .collect();
            (!order.is_empty()).then_some(SortKey::Order(order))
        }
        (_, Some(Cell::Date(start, _))) => start
            .millis(&ctx.time_zone)
            .map(|millis| SortKey::Number(millis as f64)),
        (_, Some(Cell::Checked | Cell::Pages(_) | Cell::Files(_))) => None,
    }
}

fn option_position(kind: &PropertyKind, id: &str) -> Option<usize> {
    kind.options().iter().position(|(option, _)| *option == id)
}

fn compare_keys(left: &SortKey, right: &SortKey) -> Ordering {
    match (left, right) {
        (SortKey::Number(left), SortKey::Number(right)) => {
            left.partial_cmp(right).unwrap_or(Ordering::Equal)
        }
        (SortKey::Text(left), SortKey::Text(right)) => compare_text(left, right),
        (SortKey::Order(left), SortKey::Order(right)) => left.cmp(right),
        _ => Ordering::Equal,
    }
}

/// Text order close to `Intl.Collator(locale, {sensitivity: 'base', numeric: true})`: letter
/// case is ignored and digit runs compare as numbers ("Item 2" before "Item 10"). Accents count
/// (the collator ignores them), so the shared cases use ASCII text.
fn compare_text(left: &str, right: &str) -> Ordering {
    let (mut left, mut right) = (left.chars().peekable(), right.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let digits = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut run = String::new();
                    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                        run.push(digit);
                    }
                    run
                };
                let (a, b) = (digits(&mut left), digits(&mut right));
                let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
                let order = a.len().cmp(&b.len()).then_with(|| a.cmp(b));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(a), Some(b)) => {
                left.next();
                right.next();
                let order = a.to_lowercase().cmp(b.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "query_cases.rs"]
mod cases;

#[cfg(test)]
mod kept_tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::TimestampMillis;

    fn row(title: &str) -> DatabaseRow {
        DatabaseRow {
            id: Id::now_v7(),
            title: title.to_owned(),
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
        }
    }

    #[test]
    fn a_row_being_written_stays_in_sight() {
        let (a, b, new) = (row("a"), row("b"), row(""));
        let all = vec![a.clone(), b.clone(), new.clone()];
        let titles = |rows: Vec<DatabaseRow>| rows.into_iter().map(|r| r.title).collect::<Vec<_>>();
        // The filter hid the new row: it comes last.
        assert_eq!(
            titles(with_kept(vec![b.clone(), a.clone()], &all, Some(new.id))),
            ["b", "a", ""]
        );
        // Already shown, or not kept: unchanged.
        assert_eq!(
            titles(with_kept(vec![new.clone(), a.clone()], &all, Some(new.id))),
            ["", "a"]
        );
        assert_eq!(titles(with_kept(vec![a.clone()], &all, None)), ["a"]);
        // An id that is not a row of this database adds nothing.
        assert_eq!(titles(with_kept(vec![a], &all, Some(Id::now_v7()))), ["a"]);
    }
}
