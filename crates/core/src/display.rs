//! What a cell shows, for any renderer: [`cell_display`] turns a row's value under one
//! property into a [`CellDisplay`], with option names and colours, member names, related row
//! titles and number formats resolved. Rendering it is the UI's job.

use std::collections::{BTreeMap, HashMap};

use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use serde_json::Value;

use crate::formula::Member;
use crate::numbers::{format_number, plain};
use crate::{
    CellValue, DatabaseRow, DateConfig, DateFormat, DatePoint, DateValue, Id, NumberConfig,
    OptionColor, Property, PropertyKind, RelatedPage, StatusGroup, TimeFormat, parse_value,
    relations, rollups, unique_id,
};

/// How the numbers of rollups show, by rollup property id: the format of the number property
/// they read (`rollups::number_formats`). A rollup missing here shows its number plainly.
pub type NumberFormats = HashMap<Id, NumberConfig>;

/// A search over the cells a reader sees, for [`search_rows`] and [`crate::PageRequest`].
/// Everything but `text` is what the renderer passes to [`cell_display_in`].
#[derive(Clone, Copy)]
pub struct RowSearch<'a> {
    /// A blank text finds every row.
    pub text: &'a str,
    /// The visible properties: [`crate::view_properties`].
    pub columns: &'a [&'a Property],
    pub people: &'a HashMap<Id, Member>,
    pub related_pages: &'a BTreeMap<String, RelatedPage>,
    pub number_formats: &'a NumberFormats,
    pub time_zone: &'a TimeZone,
    /// The renderer's catalog, for numbers and dates in the reader's words.
    pub tr: &'a dyn Fn(&str) -> String,
}

impl<'a> RowSearch<'a> {
    pub(crate) fn needle(&self) -> String {
        self.text.trim().to_lowercase()
    }

    /// Whether a row has the text in any one visible cell.
    pub(crate) fn matcher(self) -> impl Fn(&DatabaseRow) -> bool + 'a {
        // `localize` sets signs and symbols apart with no-break spaces, which nobody types.
        let packed = |text: &str| text.split_whitespace().collect::<String>();
        let needle = self.needle();
        let number_needle = packed(&needle);
        let style = crate::numbers::NumberStyle::from_catalog(self.tr);
        move |row| {
            needle.is_empty()
                || self.columns.iter().any(|property| {
                    let text = match cell_display_in(
                        property,
                        row,
                        self.people,
                        self.related_pages,
                        self.number_formats,
                        self.time_zone,
                    ) {
                        CellDisplay::Empty | CellDisplay::Invalid(_) | CellDisplay::Error(_) => {
                            return false;
                        }
                        CellDisplay::Checkbox(value) => value.to_string(),
                        CellDisplay::Number(text) => {
                            let shown = crate::numbers::localize(&text, &style).to_lowercase();
                            return packed(&shown).contains(&number_needle);
                        }
                        CellDisplay::Date(text) => crate::text::translate_date(&text, self.tr),
                        CellDisplay::Text(text) | CellDisplay::Link { label: text, .. } => text,
                        cell => cell.words(),
                    };
                    text.to_lowercase().contains(&needle)
                })
        }
    }
}

/// Narrow computed rows to those matching a substring in any one visible cell, in the same
/// order. Checkboxes match `true` or `false`, and numbers match with or without their spaces
/// (`75%` finds `75 %`). To read the matches in pages, set [`crate::PageRequest::search`]
/// instead: a page searched afterwards has the wrong count.
pub fn search_rows(rows: &mut Vec<DatabaseRow>, search: RowSearch<'_>) {
    rows.retain(search.matcher());
}

/// One option of a select, multi-select or status cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub color: OptionColor,
}

/// A cell, ready to render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CellDisplay {
    Empty,
    Text(String),
    /// A formatted number; tables align it to the end.
    Number(String),
    /// A date or a time, in English words ("Nov 20, 2026", "Today 07:33"): an app that
    /// translates passes it through `text::translate` (each end of a range on its own).
    Date(String),
    Tags(Vec<Tag>),
    Checkbox(bool),
    Link {
        href: String,
        label: String,
    },
    /// A formula that failed on this row.
    Error(String),
    /// A stored value that does not fit its property (text in a number, an option that is
    /// gone), as raw text capped at [`RAW_CHARS`]; every reader counts it as empty.
    Invalid(String),
}

/// How much of an invalid value's raw text [`CellDisplay::Invalid`] keeps.
pub const RAW_CHARS: usize = 200;

/// A stored value as text for people: a string as it is, anything else as JSON, capped at
/// [`RAW_CHARS`] characters and an ellipsis.
#[must_use]
pub fn raw_text(raw: &Value) -> String {
    let text = match raw {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    if text.chars().count() > RAW_CHARS {
        let mut capped: String = text.chars().take(RAW_CHARS).collect();
        capped.push('…');
        capped
    } else {
        text
    }
}

impl CellDisplay {
    /// Whether a reader sees a value: anything but empty. An unticked box is a value, and so
    /// is a status that shows its first option.
    #[must_use]
    pub fn shows_value(&self) -> bool {
        *self != Self::Empty
    }

    /// What it shows, in words: for an accessible name ("Hours: 16 h", "empty") or a sentence.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::Empty => "empty".to_owned(),
            Self::Text(text) | Self::Number(text) | Self::Date(text) => text.clone(),
            Self::Tags(tags) => tags
                .iter()
                .map(|tag| tag.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            Self::Checkbox(true) => "ticked".to_owned(),
            Self::Checkbox(false) => "not ticked".to_owned(),
            Self::Link { label, .. } => label.clone(),
            Self::Error(message) => format!("error: {message}"),
            Self::Invalid(_) => "not valid".to_owned(),
        }
    }
}

fn text(text: String) -> CellDisplay {
    if text.is_empty() {
        CellDisplay::Empty
    } else {
        CellDisplay::Text(text)
    }
}

/// The number format a property's numbers show and are typed in: a number's own, a rollup's
/// from `number_formats`; `None` for other properties (plain numbers).
#[must_use]
pub fn number_config<'a>(
    property: &'a Property,
    number_formats: &'a NumberFormats,
) -> Option<&'a NumberConfig> {
    match &property.kind {
        PropertyKind::Number(config) => Some(config),
        PropertyKind::Rollup(_) => number_formats.get(&property.id),
        _ => None,
    }
}

/// What the cell of `row` under `property` shows. `row` has its computed values (see
/// [`crate::compute`]); `people` and `related_pages` are those of the same read, and
/// `number_formats` how rollups show their numbers. Dates follow their property's date and
/// time format, with times and "relative" in UTC; [`cell_display_in`] takes the reader's zone.
#[must_use]
pub fn cell_display(
    property: &Property,
    row: &DatabaseRow,
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    number_formats: &NumberFormats,
) -> CellDisplay {
    cell_display_in(
        property,
        row,
        people,
        related_pages,
        number_formats,
        &TimeZone::UTC,
    )
}

/// [`cell_display`] for a person in `time_zone`: times show there and "Today" is their day.
/// Pass the zone of the read's [`crate::QueryContext`], so a cell shows the day it filters by.
/// A date without a time is the same day everywhere.
#[must_use]
pub fn cell_display_in(
    property: &Property,
    row: &DatabaseRow,
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    number_formats: &NumberFormats,
    time_zone: &TimeZone,
) -> CellDisplay {
    let now = Timestamp::now().to_zoned(time_zone.clone());
    let name = |id: &Id| people.get(id).map(|member| member.name.clone());
    let names = |ids: &[Id]| ids.iter().filter_map(name).collect::<Vec<_>>().join(", ");
    let raw = row.values.get(&property.id.to_string());
    match &property.kind {
        PropertyKind::Title => return text(row.title.clone()),
        PropertyKind::CreatedTime(config) => {
            return CellDisplay::Date(time_text(&row.created_at.to_string(), config, &now));
        }
        PropertyKind::LastEditedTime(config) => {
            return CellDisplay::Date(time_text(&row.updated_at.to_string(), config, &now));
        }
        PropertyKind::CreatedBy => return text(names(&[row.created_by])),
        PropertyKind::LastEditedBy => return text(names(&[row.updated_by])),
        PropertyKind::Relation(_) => return text(relations::titles(raw, related_pages)),
        PropertyKind::Reference(_) => return text(crate::references::titles(raw, related_pages)),
        PropertyKind::Rollup(config) => {
            return raw.map_or(CellDisplay::Empty, |value| {
                let format = number_formats.get(&property.id);
                let shown = rollups::shown_text_in(config, value, format, &now);
                if value.is_number() {
                    CellDisplay::Number(shown)
                } else {
                    text(shown)
                }
            });
        }
        PropertyKind::Formula(_) => {
            return raw.map_or(CellDisplay::Empty, |value| {
                computed(value, people, related_pages, &now)
            });
        }
        PropertyKind::Button(config) => {
            return text(if config.label.is_empty() {
                property.name.clone()
            } else {
                config.label.clone()
            });
        }
        _ => {}
    }
    let tag = |id: &str| tag_of(&property.kind, id);
    let parsed = match raw {
        Some(raw) => match parse_value(&property.kind, raw) {
            Ok(value) => value,
            Err(()) => return CellDisplay::Invalid(raw_text(raw)),
        },
        None => None,
    };
    let Some(value) = parsed else {
        if property.kind == PropertyKind::Checkbox {
            return CellDisplay::Checkbox(false);
        }
        // A status is never empty: a row without a value is in the first `todo` option.
        if let PropertyKind::Status(options) = &property.kind
            && let Some(option) = options
                .iter()
                .find(|option| option.group == StatusGroup::Todo)
        {
            return CellDisplay::Tags(vec![Tag {
                name: option.name.clone(),
                color: option.color,
            }]);
        }
        return CellDisplay::Empty;
    };
    match value {
        CellValue::Text(value) => match property.kind {
            PropertyKind::Email => CellDisplay::Link {
                href: format!("mailto:{value}"),
                label: value,
            },
            PropertyKind::Phone => CellDisplay::Link {
                href: format!("tel:{}", value.replace(' ', "")),
                label: value,
            },
            _ => text(value),
        },
        CellValue::Url(url) => CellDisplay::Link {
            label: url
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_owned(),
            href: url,
        },
        CellValue::Number(number) => CellDisplay::Number(match &property.kind {
            PropertyKind::Number(config) => format_number(number, config),
            _ => plain(number),
        }),
        CellValue::Choice(id) => CellDisplay::Tags(tag(&id).into_iter().collect()),
        CellValue::Choices(ids) => CellDisplay::Tags(ids.iter().filter_map(|id| tag(id)).collect()),
        CellValue::Date(date) => CellDisplay::Date(match &property.kind {
            PropertyKind::Date(config) => date_text(&date, config, &now),
            _ => date_text(&date, &DateConfig::default(), &now),
        }),
        CellValue::People(ids) => text(names(&ids)),
        CellValue::Checked => CellDisplay::Checkbox(true),
        CellValue::Files(files) => text(
            files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        CellValue::UniqueId(number) => text(unique_id::text(&property.kind, number)),
        CellValue::Pages(_) => CellDisplay::Empty,
    }
}

/// What one stored value of `property` shows, as its cell would: for a message that names a
/// value outside a row, such as "Changed to 31 h". Only stored kinds; a computed one is empty.
/// Times are in UTC; [`value_display_in`] takes the reader's zone.
#[must_use]
pub fn value_display(property: &Property, raw: Option<&Value>) -> CellDisplay {
    value_display_in(property, raw, &TimeZone::UTC)
}

/// [`value_display`] for a person in `time_zone`, as [`cell_display_in`].
#[must_use]
pub fn value_display_in(
    property: &Property,
    raw: Option<&Value>,
    time_zone: &TimeZone,
) -> CellDisplay {
    let nobody = Id::nil();
    let row = DatabaseRow {
        id: nobody,
        title: String::new(),
        icon: None,
        position: 0,
        version: 0,
        created_at: crate::TimestampMillis::from_millis(0),
        created_by: nobody,
        updated_at: crate::TimestampMillis::from_millis(0),
        updated_by: nobody,
        has_content: false,
        values: raw
            .map(|raw| (property.id.to_string(), raw.clone()))
            .into_iter()
            .collect(),
        hidden_links: BTreeMap::new(),
        preview: None,
    };
    cell_display_in(
        property,
        &row,
        &HashMap::new(),
        &BTreeMap::new(),
        &HashMap::new(),
        time_zone,
    )
}

fn tag_of(kind: &PropertyKind, id: &str) -> Option<Tag> {
    let (name, color) = match kind {
        PropertyKind::Select(options) | PropertyKind::MultiSelect(options) => options
            .iter()
            .find(|option| option.id == id)
            .map(|option| (&option.name, option.color))?,
        PropertyKind::Status(options) => options
            .iter()
            .find(|option| option.id == id)
            .map(|option| (&option.name, option.color))?,
        _ => return None,
    };
    Some(Tag {
        name: name.clone(),
        color,
    })
}

/// A formula result: a number, a text, a boolean, a date, a person or row id, a list of
/// these, or `{"error": message}`.
fn computed(
    value: &Value,
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    now: &Zoned,
) -> CellDisplay {
    let word = |word: &str| {
        word.parse::<Id>()
            .ok()
            .and_then(|id| people.get(&id).map(|member| member.name.clone()))
            .or_else(|| related_pages.get(word).map(|page| page.title.clone()))
            .unwrap_or_else(|| word.to_owned())
    };
    let item = |value: &Value| match value {
        Value::String(value) => word(value),
        Value::Number(number) => number.as_f64().map(plain).unwrap_or_default(),
        Value::Bool(flag) => flag.to_string(),
        Value::Object(_) => date_json(value, now).unwrap_or_default(),
        _ => String::new(),
    };
    match value {
        Value::Object(object) => match object.get("error").and_then(Value::as_str) {
            Some(message) => CellDisplay::Error(message.to_owned()),
            None => text(date_json(value, now).unwrap_or_default()),
        },
        Value::Bool(flag) => CellDisplay::Checkbox(*flag),
        Value::Number(_) => CellDisplay::Number(item(value)),
        Value::Array(list) => text(
            list.iter()
                .map(item)
                .filter(|shown| !shown.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        other => text(item(other)),
    }
}

/// A formula's date result in the default date format.
fn date_json(value: &Value, now: &Zoned) -> Option<String> {
    let start = value.get("start")?.as_str()?;
    Some(stored_date_text(
        start,
        value.get("end").and_then(Value::as_str),
        now,
    ))
}

/// A date value in its property's format: `Nov 9, 2026`, `2026-11-09` or `Today`, with
/// `14:00` or `2:00 PM` for a time; a range joins both ends with an arrow. `now` is the
/// reader's: their zone and today.
fn date_text(date: &DateValue, config: &DateConfig, now: &Zoned) -> String {
    let shown = |point: &DatePoint| point_text(point, config, now);
    match &date.end {
        Some(end) => format!("{} → {}", shown(&date.start), shown(end)),
        None => shown(&date.start),
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn point_text(point: &DatePoint, config: &DateConfig, now: &Zoned) -> String {
    let read = match point {
        DatePoint::Day(day) => day.parse().ok().map(|date| (date, None)),
        DatePoint::Moment(at) => at.parse::<Timestamp>().ok().map(|at| {
            let at = at.to_zoned(now.time_zone().clone());
            (at.date(), Some(at.strftime("%H:%M").to_string()))
        }),
    };
    let Some((date, time)): Option<(jiff::civil::Date, _)> = read else {
        return moment(point.as_str());
    };
    let short = || {
        let month = MONTHS[usize::try_from(date.month() - 1).unwrap_or_default()];
        format!("{month} {}, {}", date.day(), date.year())
    };
    let day_text = match config.date_format {
        DateFormat::Iso => date.to_string(),
        DateFormat::Short => short(),
        DateFormat::Relative => match (date - now.date()).get_days() {
            0 => "Today".to_owned(),
            1 => "Tomorrow".to_owned(),
            -1 => "Yesterday".to_owned(),
            _ => short(),
        },
    };
    let Some(time) = time else {
        return day_text;
    };
    let time_text = match config.time_format {
        TimeFormat::TwentyFourHour => time,
        TimeFormat::TwelveHour => {
            let (hour, minute) = time.split_once(':').unwrap_or((&time, "00"));
            let hour: u8 = hour.parse().unwrap_or_default();
            let half = if hour < 12 { "AM" } else { "PM" };
            let hour = match hour % 12 {
                0 => 12,
                other => other,
            };
            format!("{hour}:{minute} {half}")
        }
    };
    format!("{day_text} {time_text}")
}

/// A stored moment (`2026-10-27T07:33:00Z`) in a date and time format, as a date property's
/// value with a time shows: created and edited times read like the dates beside them.
pub(crate) fn time_text(iso: &str, config: &DateConfig, now: &Zoned) -> String {
    match DatePoint::parse(iso) {
        Some(point) => point_text(&point, config, now),
        None => moment(iso),
    }
}

/// A date or range as stored (`start`, `end`) in the default date format, for values with no
/// date settings of their own (a rollup's).
pub(crate) fn stored_date_text(start: &str, end: Option<&str>, now: &Zoned) -> String {
    let text = end.map_or_else(|| start.to_owned(), |end| format!("{start}/{end}"));
    DateValue::from_text(&text).map_or_else(
        || moment(start),
        |value| date_text(&value, &DateConfig::default(), now),
    )
}

/// Text that is not a date or a time, as near to one as it reads: `2026-11-09T14:00` as
/// `2026-11-09 14:00`.
fn moment(iso: &str) -> String {
    match iso.split_once('T') {
        Some((day, time)) => format!("{day} {}", &time[..5.min(time.len())]),
        None => iso.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_their_format() {
        let now: Zoned = "2026-11-13T12:00:00[UTC]".parse().unwrap();
        let config = |date_format, time_format| DateConfig {
            date_format,
            time_format,
        };
        let value = |text: &str| DateValue::from_text(text).unwrap();
        let short = config(DateFormat::Short, TimeFormat::TwentyFourHour);
        let iso = config(DateFormat::Iso, TimeFormat::TwelveHour);
        let relative = config(DateFormat::Relative, TimeFormat::TwentyFourHour);
        assert_eq!(date_text(&value("2026-11-09"), &short, &now), "Nov 9, 2026");
        assert_eq!(
            date_text(&value("2026-11-09T14:05:00Z"), &short, &now),
            "Nov 9, 2026 14:05"
        );
        assert_eq!(
            date_text(&value("2026-11-09T14:05:00Z"), &iso, &now),
            "2026-11-09 2:05 PM"
        );
        assert_eq!(
            date_text(&value("2026-11-09T00:30:00Z"), &iso, &now),
            "2026-11-09 12:30 AM"
        );
        assert_eq!(date_text(&value("2026-11-13"), &relative, &now), "Today");
        assert_eq!(date_text(&value("2026-11-14"), &relative, &now), "Tomorrow");
        assert_eq!(
            date_text(&value("2026-11-12"), &relative, &now),
            "Yesterday"
        );
        assert_eq!(
            date_text(&value("2026-12-01"), &relative, &now),
            "Dec 1, 2026"
        );
        assert_eq!(
            date_text(&value("2026-11-09/2026-11-12"), &short, &now),
            "Nov 9, 2026 → Nov 12, 2026"
        );
    }

    /// The day a cell shows is the day it filters by: both are the reader's.
    #[test]
    fn times_show_in_the_readers_zone_as_they_filter() {
        use crate::{
            FilterGroup, FilterNode, FilterOperator, FilterRule, QueryContext, query_rows,
        };
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        let now: Timestamp = "2026-12-22T09:00:00Z".parse().unwrap();
        let property = |kind| Property {
            id: Id::now_v7(),
            name: "When".to_owned(),
            kind,
            position: 0,
        };
        let created = property(PropertyKind::CreatedTime(DateConfig::default()));
        let due = property(PropertyKind::Date(DateConfig::default()));
        // 00:30 on Dec 22 in Berlin.
        let late: Timestamp = "2026-12-21T23:30:00Z".parse().unwrap();
        let at = crate::TimestampMillis::from_millis(late.as_millisecond());
        let row = DatabaseRow {
            id: Id::now_v7(),
            title: String::new(),
            icon: None,
            position: 0,
            version: 0,
            created_at: at,
            created_by: Id::nil(),
            updated_at: at,
            updated_by: Id::nil(),
            has_content: false,
            values: [(
                due.id.to_string(),
                serde_json::json!({ "start": "2026-12-21T23:30:00Z" }),
            )]
            .into(),
            hidden_links: BTreeMap::new(),
            preview: None,
        };
        let shown = |property: &Property, zone: &TimeZone| {
            cell_display_in(
                property,
                &row,
                &HashMap::new(),
                &BTreeMap::new(),
                &HashMap::new(),
                zone,
            )
        };
        let properties = [created, due];
        for property in &properties {
            for (zone, day, text) in [
                (&berlin, "2026-12-22", "Dec 22, 2026 00:30"),
                (&TimeZone::UTC, "2026-12-21", "Dec 21, 2026 23:30"),
            ] {
                assert_eq!(shown(property, zone), CellDisplay::Date(text.to_owned()));
                let filter = FilterGroup {
                    children: vec![FilterNode::Rule(FilterRule {
                        property_id: property.id,
                        operator: FilterOperator::Is,
                        value: day.into(),
                    })],
                    ..FilterGroup::default()
                };
                let ctx = QueryContext {
                    user_id: Id::nil(),
                    now,
                    time_zone: zone.clone(),
                    members: HashMap::new(),
                    related: HashMap::new(),
                };
                let found = query_rows(vec![row.clone()], &properties, &filter, &[], &ctx);
                assert_eq!(found.len(), 1, "{text}");
            }
        }
        // "Today" is the reader's day, a day without a time is the same everywhere, and a
        // rollup's or formula's dates follow too.
        let relative = DateConfig {
            date_format: DateFormat::Relative,
            time_format: TimeFormat::TwentyFourHour,
        };
        let now = now.to_zoned(berlin);
        let text =
            |stored: &str| date_text(&DateValue::from_text(stored).unwrap(), &relative, &now);
        assert_eq!(text("2026-12-21T23:30:00Z"), "Today 00:30");
        assert_eq!(text("2026-12-21"), "Yesterday");
        assert_eq!(
            stored_date_text("2026-12-21T23:30:00Z", None, &now),
            "Dec 22, 2026 00:30"
        );
    }

    /// Created and edited times read like the dates of the same database: the date format
    /// and the time format of their own settings, by default "Oct 27, 2026 07:33".
    #[test]
    fn created_and_edited_times_follow_a_date_format() {
        use crate::{DatabaseRow, Property, PropertyKind, TimestampMillis};
        let at = |millis| TimestampMillis::from_millis(millis);
        // 2026-10-27T07:33:00Z and 2026-11-13T18:05:00Z.
        let row = DatabaseRow {
            id: Id::now_v7(),
            title: String::new(),
            icon: None,
            position: 0,
            version: 0,
            created_at: at(1_793_086_380_000),
            created_by: Id::nil(),
            updated_at: at(1_794_593_100_000),
            updated_by: Id::nil(),
            has_content: false,
            values: BTreeMap::new(),
            hidden_links: BTreeMap::new(),
            preview: None,
        };
        let shown = |kind: PropertyKind| {
            let property = Property {
                id: Id::now_v7(),
                name: "When".to_owned(),
                kind,
                position: 0,
            };
            cell_display(
                &property,
                &row,
                &HashMap::new(),
                &BTreeMap::new(),
                &HashMap::new(),
            )
        };
        assert_eq!(
            shown(PropertyKind::CreatedTime(DateConfig::default())),
            CellDisplay::Date("Oct 27, 2026 07:33".to_owned())
        );
        let iso_12h = DateConfig {
            date_format: DateFormat::Iso,
            time_format: TimeFormat::TwelveHour,
        };
        assert_eq!(
            shown(PropertyKind::LastEditedTime(iso_12h)),
            CellDisplay::Date("2026-11-13 6:05 PM".to_owned())
        );
        // Stored configs written before these had settings read as the default.
        let kind = PropertyKind::parse(
            crate::PropertyType::CreatedTime,
            Some(&serde_json::json!({})),
        )
        .unwrap();
        assert_eq!(kind, PropertyKind::CreatedTime(DateConfig::default()));
        assert_eq!(
            kind.config_json(),
            serde_json::json!({ "date_format": "short", "time_format": "24h" })
        );
    }

    /// A rollup's dates (earliest, latest, a range, shown original) read like dates too, not
    /// as stored.
    #[test]
    fn a_rollup_shows_its_dates_formatted() {
        use crate::{RollupConfig, RollupFunction};
        let config = RollupConfig {
            relation_property_id: Id::nil(),
            target_property_id: Id::nil(),
            function: RollupFunction::EarliestDate,
        };
        let shown = |value: serde_json::Value| rollups::shown_text(&config, &value, None);
        assert_eq!(
            shown(serde_json::json!({ "start": "2026-11-20" })),
            "Nov 20, 2026"
        );
        assert_eq!(
            shown(serde_json::json!({ "start": "2026-11-20", "end": "2026-11-24" })),
            "Nov 20, 2026 → Nov 24, 2026"
        );
        assert_eq!(
            shown(serde_json::json!([{ "start": "2026-10-27T07:33:00Z" }, "Draft"])),
            "Oct 27, 2026 07:33, Draft"
        );
        // A formula's date result too.
        let formula = crate::Property {
            id: Id::now_v7(),
            name: "Next".to_owned(),
            kind: crate::PropertyKind::Formula(Default::default()),
            position: 0,
        };
        let mut row = crate::DatabaseRow {
            id: Id::now_v7(),
            title: String::new(),
            icon: None,
            position: 0,
            version: 0,
            created_at: crate::TimestampMillis::from_millis(0),
            created_by: Id::nil(),
            updated_at: crate::TimestampMillis::from_millis(0),
            updated_by: Id::nil(),
            has_content: false,
            values: BTreeMap::new(),
            hidden_links: BTreeMap::new(),
            preview: None,
        };
        row.values.insert(
            formula.id.to_string(),
            serde_json::json!({ "start": "2026-11-20" }),
        );
        assert_eq!(
            cell_display(
                &formula,
                &row,
                &HashMap::new(),
                &BTreeMap::new(),
                &HashMap::new()
            ),
            CellDisplay::Text("Nov 20, 2026".to_owned())
        );
        // An export keeps the stored form.
        assert_eq!(
            rollups::text(&config, &serde_json::json!({ "start": "2026-11-20" }), None),
            "2026-11-20"
        );
    }

    #[test]
    fn times_drop_seconds_and_the_zone() {
        assert_eq!(moment("2026-11-09"), "2026-11-09");
        assert_eq!(moment("2026-11-09T14:00:00Z"), "2026-11-09 14:00");
        assert_eq!(moment("2026-01-31T09:00:00.123Z"), "2026-01-31 09:00");
    }
}
