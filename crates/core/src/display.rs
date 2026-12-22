//! What a cell shows, for any renderer: [`cell_display`] turns a row's value under one
//! property into a [`CellDisplay`], with option names and colours, member names, related row
//! titles and number formats resolved. Rendering it is the UI's job.

use std::collections::{BTreeMap, HashMap};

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

/// Narrow sorted, computed rows to those matching a substring in any one visible cell.
/// Pass [`crate::view_properties`] and the same catalog as the renderer. Checkboxes match
/// `true` or `false`, and numbers match with or without their spaces (`75%` finds `75 %`).
/// Blank searches leave the rows alone.
pub fn search_rows(
    rows: &mut Vec<DatabaseRow>,
    search: &str,
    columns: &[&Property],
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    number_formats: &NumberFormats,
    tr: &dyn Fn(&str) -> String,
) {
    let needle = search.trim().to_lowercase();
    if needle.is_empty() {
        return;
    }
    // `localize` sets signs and symbols apart with no-break spaces, which nobody types.
    let packed = |text: &str| text.split_whitespace().collect::<String>();
    let number_needle = packed(&needle);
    let style = crate::numbers::NumberStyle::from_catalog(tr);
    rows.retain(|row| {
        columns.iter().any(|property| {
            let text = match cell_display(property, row, people, related_pages, number_formats) {
                CellDisplay::Empty | CellDisplay::Invalid(_) | CellDisplay::Error(_) => {
                    return false;
                }
                CellDisplay::Checkbox(value) => value.to_string(),
                CellDisplay::Number(text) => {
                    let shown = crate::numbers::localize(&text, &style).to_lowercase();
                    return packed(&shown).contains(&number_needle);
                }
                CellDisplay::Date(text) => crate::text::translate_date(&text, tr),
                CellDisplay::Text(text) | CellDisplay::Link { label: text, .. } => text,
                cell => cell.words(),
            };
            text.to_lowercase().contains(&needle)
        })
    });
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
/// time format; "relative" counts from today in UTC.
#[must_use]
pub fn cell_display(
    property: &Property,
    row: &DatabaseRow,
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    number_formats: &NumberFormats,
) -> CellDisplay {
    let name = |id: &Id| people.get(id).map(|member| member.name.clone());
    let names = |ids: &[Id]| ids.iter().filter_map(name).collect::<Vec<_>>().join(", ");
    let raw = row.values.get(&property.id.to_string());
    match &property.kind {
        PropertyKind::Title => return text(row.title.clone()),
        PropertyKind::CreatedTime(config) => {
            return CellDisplay::Date(time_text(&row.created_at.to_string(), config));
        }
        PropertyKind::LastEditedTime(config) => {
            return CellDisplay::Date(time_text(&row.updated_at.to_string(), config));
        }
        PropertyKind::CreatedBy => return text(names(&[row.created_by])),
        PropertyKind::LastEditedBy => return text(names(&[row.updated_by])),
        PropertyKind::Relation(_) => return text(relations::titles(raw, related_pages)),
        PropertyKind::Reference(_) => return text(crate::references::titles(raw, related_pages)),
        PropertyKind::Rollup(config) => {
            return raw.map_or(CellDisplay::Empty, |value| {
                let shown = rollups::shown_text(config, value, number_formats.get(&property.id));
                if value.is_number() {
                    CellDisplay::Number(shown)
                } else {
                    text(shown)
                }
            });
        }
        PropertyKind::Formula(_) => {
            return raw.map_or(CellDisplay::Empty, |value| {
                computed(value, people, related_pages)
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
            PropertyKind::Date(config) => date_text(&date, config, today()),
            _ => date_text(&date, &DateConfig::default(), today()),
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
#[must_use]
pub fn value_display(property: &Property, raw: Option<&Value>) -> CellDisplay {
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
    cell_display(
        property,
        &row,
        &HashMap::new(),
        &BTreeMap::new(),
        &HashMap::new(),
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
        Value::Object(_) => date_json(value).unwrap_or_default(),
        _ => String::new(),
    };
    match value {
        Value::Object(object) => match object.get("error").and_then(Value::as_str) {
            Some(message) => CellDisplay::Error(message.to_owned()),
            None => text(date_json(value).unwrap_or_default()),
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
fn date_json(value: &Value) -> Option<String> {
    let start = value.get("start")?.as_str()?;
    Some(stored_date_text(
        start,
        value.get("end").and_then(Value::as_str),
    ))
}

/// Today in UTC, for relative dates.
fn today() -> jiff::civil::Date {
    jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date()
}

/// A date value in its property's format: `Nov 9, 2026`, `2026-11-09` or `Today`, with
/// `14:00` or `2:00 PM` for a time; a range joins both ends with an arrow.
fn date_text(date: &DateValue, config: &DateConfig, today: jiff::civil::Date) -> String {
    let shown = |point: &DatePoint| point_text(point, config, today);
    match &date.end {
        Some(end) => format!("{} → {}", shown(&date.start), shown(end)),
        None => shown(&date.start),
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn point_text(point: &DatePoint, config: &DateConfig, today: jiff::civil::Date) -> String {
    let iso = point.as_str();
    let (day, time) = match iso.split_once('T') {
        Some((day, time)) => (day, Some(&time[..5.min(time.len())])),
        None => (iso, None),
    };
    let Ok(date) = day.parse::<jiff::civil::Date>() else {
        return moment(iso);
    };
    let short = || {
        let month = MONTHS[usize::try_from(date.month() - 1).unwrap_or_default()];
        format!("{month} {}, {}", date.day(), date.year())
    };
    let day_text = match config.date_format {
        DateFormat::Iso => day.to_owned(),
        DateFormat::Short => short(),
        DateFormat::Relative => match (date - today).get_days() {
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
        TimeFormat::TwentyFourHour => time.to_owned(),
        TimeFormat::TwelveHour => {
            let (hour, minute) = time.split_once(':').unwrap_or((time, "00"));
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
pub(crate) fn time_text(iso: &str, config: &DateConfig) -> String {
    match DatePoint::parse(iso) {
        Some(point) => point_text(&point, config, today()),
        None => moment(iso),
    }
}

/// A date or range as stored (`start`, `end`) in the default date format, for values with no
/// date settings of their own (a rollup's).
pub(crate) fn stored_date_text(start: &str, end: Option<&str>) -> String {
    let text = end.map_or_else(|| start.to_owned(), |end| format!("{start}/{end}"));
    DateValue::from_text(&text).map_or_else(
        || moment(start),
        |value| date_text(&value, &DateConfig::default(), today()),
    )
}

/// `2026-11-09` as it is, `2026-11-09T14:00:00Z` as `2026-11-09 14:00` (UTC).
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
        let today: jiff::civil::Date = "2026-11-13".parse().unwrap();
        let config = |date_format, time_format| DateConfig {
            date_format,
            time_format,
        };
        let value = |text: &str| DateValue::from_text(text).unwrap();
        let short = config(DateFormat::Short, TimeFormat::TwentyFourHour);
        let iso = config(DateFormat::Iso, TimeFormat::TwelveHour);
        let relative = config(DateFormat::Relative, TimeFormat::TwentyFourHour);
        assert_eq!(
            date_text(&value("2026-11-09"), &short, today),
            "Nov 9, 2026"
        );
        assert_eq!(
            date_text(&value("2026-11-09T14:05:00Z"), &short, today),
            "Nov 9, 2026 14:05"
        );
        assert_eq!(
            date_text(&value("2026-11-09T14:05:00Z"), &iso, today),
            "2026-11-09 2:05 PM"
        );
        assert_eq!(
            date_text(&value("2026-11-09T00:30:00Z"), &iso, today),
            "2026-11-09 12:30 AM"
        );
        assert_eq!(date_text(&value("2026-11-13"), &relative, today), "Today");
        assert_eq!(
            date_text(&value("2026-11-14"), &relative, today),
            "Tomorrow"
        );
        assert_eq!(
            date_text(&value("2026-11-12"), &relative, today),
            "Yesterday"
        );
        assert_eq!(
            date_text(&value("2026-12-01"), &relative, today),
            "Dec 1, 2026"
        );
        assert_eq!(
            date_text(&value("2026-11-09/2026-11-12"), &short, today),
            "Nov 9, 2026 → Nov 12, 2026"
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
