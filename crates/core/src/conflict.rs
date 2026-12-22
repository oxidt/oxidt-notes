//! What an editor says when the value it edits was changed by someone else meanwhile: one
//! short sentence, and the two choices as a person would say them ("Keep 31 h", "Use 50 h",
//! "Untick it", "Leave it empty"). The rule lives here so every editor words it the same.

use serde_json::Value;

use crate::{CellDisplay, Property, PropertyKind, value_display_in};

/// A value longer than this is not repeated on a button.
const NAMED: usize = 24;
/// Nor longer than this in the sentence.
const SAID: usize = 60;

/// The sentence and the two choices. `keep` leaves the other person's value (the safe default);
/// `replace` writes the person's own. `theirs` carries a title or a long text in full: a title
/// to put back in its field, a body for a reader to see before choosing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub message: String,
    pub keep: String,
    pub replace: String,
    pub theirs: Option<String>,
}

fn cut(text: &str, at: usize) -> String {
    if text.chars().count() > at {
        let short: String = text.chars().take(at).collect();
        format!("{}\u{2026}", short.trim_end())
    } else {
        text.to_owned()
    }
}

/// The buttons for "their" and "your" value when it is too long to repeat: whole sentences,
/// so each language can word them (`text::templates`).
fn too_long(kind: &PropertyKind) -> (&'static str, &'static str) {
    match kind {
        PropertyKind::MultiSelect(_) => ("Keep their tags", "Use your tags"),
        PropertyKind::Date(_) => ("Keep their date", "Use your date"),
        PropertyKind::Number(_) => ("Keep their number", "Use your number"),
        PropertyKind::Select(_) | PropertyKind::Status(_) => {
            ("Keep their choice", "Use your choice")
        }
        _ => ("Keep their text", "Use your text"),
    }
}

/// A conflict on one stored value of `property`: what it is now (`theirs`) and what the person
/// tried to write (`mine`), both as stored. Numbers are named in English and
/// times in UTC; [`of_value_in`] names them as a person reads them.
#[must_use]
pub fn of_value(property: &Property, theirs: Option<&Value>, mine: Option<&Value>) -> Conflict {
    of_value_in(
        property,
        theirs,
        mine,
        &crate::numbers::NumberStyle::ENGLISH,
        &jiff::tz::TimeZone::UTC,
    )
}

/// [`of_value`] for a person who reads numbers in `style` ("Keep 1.234,5") and times in
/// `time_zone`.
#[must_use]
pub fn of_value_in(
    property: &Property,
    theirs: Option<&Value>,
    mine: Option<&Value>,
    style: &crate::numbers::NumberStyle,
    time_zone: &jiff::tz::TimeZone,
) -> Conflict {
    let theirs_shown = value_display_in(property, theirs, time_zone);
    let mine_shown = value_display_in(property, mine, time_zone);
    if property.kind == PropertyKind::Checkbox {
        let ticked = theirs_shown == CellDisplay::Checkbox(true);
        return Conflict {
            message: if ticked { "Ticked" } else { "Unticked" }.to_owned()
                + " while you were editing.",
            keep: if ticked {
                "Keep it ticked"
            } else {
                "Keep it unticked"
            }
            .to_owned(),
            replace: if ticked { "Untick it" } else { "Tick it" }.to_owned(),
            theirs: None,
        };
    }
    let text = matches!(
        property.kind,
        PropertyKind::Text | PropertyKind::Url | PropertyKind::Email | PropertyKind::Phone
    );
    let (keep_theirs, use_yours) = too_long(&property.kind);
    let words = |shown: &CellDisplay| match shown {
        CellDisplay::Empty => None,
        CellDisplay::Number(number) => Some(crate::numbers::localize(number, style)),
        other => Some(other.words()),
    };
    let (theirs_words, mine_words) = (words(&theirs_shown), words(&mine_shown));
    let message = match &theirs_words {
        None => "Cleared while you were editing.".to_owned(),
        Some(words) if text => format!("Changed to “{}” while you were editing.", cut(words, SAID)),
        Some(words) => format!("Changed to {} while you were editing.", cut(words, SAID)),
    };
    let keep = match &theirs_words {
        None => "Leave it empty".to_owned(),
        Some(words) if words.chars().count() <= NAMED && text => format!("Keep “{words}”"),
        Some(words) if words.chars().count() <= NAMED => format!("Keep {words}"),
        Some(_) => keep_theirs.to_owned(),
    };
    let replace = match &mine_words {
        None => "Clear it".to_owned(),
        Some(words) if words.chars().count() <= NAMED && text => format!("Use “{words}”"),
        Some(words) if words.chars().count() <= NAMED => format!("Use {words}"),
        Some(_) => use_yours.to_owned(),
    };
    Conflict {
        message,
        keep,
        replace,
        theirs: None,
    }
}

/// A conflict on a title.
#[must_use]
pub fn of_title(theirs: &str, mine: &str) -> Conflict {
    // A title is named on its button when it is short, else "their title" / "your title".
    let short = |title: &str| title.chars().count() <= NAMED;
    Conflict {
        message: if theirs.trim().is_empty() {
            "Cleared while you were editing.".to_owned()
        } else {
            format!(
                "Renamed to “{}” while you were editing. Yours stays in the history.",
                cut(theirs, SAID)
            )
        },
        keep: if theirs.trim().is_empty() {
            "Leave it empty".to_owned()
        } else if short(theirs) {
            format!("Keep “{theirs}”")
        } else {
            "Keep their title".to_owned()
        },
        replace: if mine.trim().is_empty() {
            "Clear it".to_owned()
        } else if short(mine) {
            format!("Use “{mine}”")
        } else {
            "Use your title".to_owned()
        },
        // The editor puts it back in the field when theirs is kept.
        theirs: Some(theirs.to_owned()),
    }
}

/// A conflict on a long text (a body): too long to name, so their version comes in full, to
/// read before choosing. The app keeps the losing text as a conflict copy in the history
/// (`history::VersionKind::Conflict`), so neither choice loses writing, and the sentence
/// says so. A title's copy is kept the same way.
#[must_use]
pub fn of_text(theirs: &str) -> Conflict {
    Conflict {
        message: if theirs.trim().is_empty() {
            "Cleared by someone else while you were editing. Yours stays in the history either way."
                .to_owned()
        } else {
            "Changed by someone else while you were editing. Yours stays in the history either way."
                .to_owned()
        },
        keep: "Keep theirs".to_owned(),
        replace: "Use mine".to_owned(),
        theirs: Some(theirs.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn property(property_type: &str, config: Value) -> Property {
        Property::from_stored(
            &crate::Id::now_v7().to_string(),
            "P".to_owned(),
            property_type,
            &config.to_string(),
            0,
        )
        .unwrap()
    }

    fn said(conflict: &Conflict) -> (&str, &str, &str) {
        (&conflict.message, &conflict.keep, &conflict.replace)
    }

    #[test]
    fn numbers_are_named_in_the_readers_marks() {
        let money = property("number", json!({ "format": "currency", "currency": "EUR" }));
        let german = crate::numbers::NumberStyle {
            decimal: ',',
            group: '.',
            symbol_after: true,
            percent_space: true,
        };
        let berlin = jiff::tz::TimeZone::get("Europe/Berlin").unwrap();
        let c = of_value_in(
            &money,
            Some(&json!(1234.5)),
            Some(&json!(2)),
            &german,
            &berlin,
        );
        assert_eq!(
            said(&c),
            (
                "Changed to 1.234,50\u{a0}€ while you were editing.",
                "Keep 1.234,50\u{a0}€",
                "Use 2,00\u{a0}€",
            )
        );
        // A time is the one its cell shows.
        let due = property("date", json!({}));
        let late = json!({ "start": "2026-12-21T23:30:00Z" });
        assert_eq!(
            of_value_in(&due, Some(&late), None, &german, &berlin).keep,
            "Keep Dec 22, 2026 00:30"
        );
        // An agent's stay English.
        assert_eq!(
            of_value(&money, Some(&json!(1234.5)), None).keep,
            "Keep €1,234.50"
        );
    }

    #[test]
    fn each_kind_of_value_is_worded_as_a_person_would() {
        let hours = property("number", json!({ "format": "number", "unit": "h" }));
        let thin = "\u{2009}";
        // A number with its unit.
        let c = of_value(&hours, Some(&json!(31)), Some(&json!(50)));
        assert_eq!(
            said(&c),
            (
                &*format!("Changed to 31{thin}h while you were editing."),
                &*format!("Keep 31{thin}h"),
                &*format!("Use 50{thin}h"),
            )
        );
        // Cleared by them, cleared by me.
        let c = of_value(&hours, None, Some(&json!(50)));
        assert_eq!(
            said(&c),
            (
                "Cleared while you were editing.",
                "Leave it empty",
                &*format!("Use 50{thin}h")
            )
        );
        assert_eq!(of_value(&hours, Some(&json!(31)), None).replace, "Clear it");
        // A checkbox.
        let done = property("checkbox", json!({}));
        assert_eq!(
            said(&of_value(&done, Some(&json!(true)), None)),
            (
                "Ticked while you were editing.",
                "Keep it ticked",
                "Untick it"
            )
        );
        assert_eq!(
            said(&of_value(&done, None, Some(&json!(true)))),
            (
                "Unticked while you were editing.",
                "Keep it unticked",
                "Tick it"
            )
        );
        // Tags: one, several, too many to name.
        let tags = property(
            "multi_select",
            json!({ "options": [
                { "id": "a", "name": "Design", "color": "blue" },
                { "id": "b", "name": "Build", "color": "red" },
                { "id": "c", "name": "Quality assurance", "color": "green" },
            ] }),
        );
        let c = of_value(&tags, Some(&json!(["a", "b"])), Some(&json!(["a"])));
        assert_eq!(
            said(&c),
            (
                "Changed to Design, Build while you were editing.",
                "Keep Design, Build",
                "Use Design"
            )
        );
        let c = of_value(&tags, Some(&json!(["a", "b", "c"])), Some(&json!(["c"])));
        assert_eq!(
            (c.keep.as_str(), c.replace.as_str()),
            ("Keep their tags", "Use Quality assurance")
        );
        // A date and a range.
        let due = property("date", json!({}));
        let c = of_value(
            &due,
            Some(&json!({ "start": "2026-11-20" })),
            Some(&json!({ "start": "2026-11-22" })),
        );
        assert_eq!(
            (c.keep.as_str(), c.replace.as_str()),
            ("Keep Nov 20, 2026", "Use Nov 22, 2026")
        );
        let c = of_value(
            &due,
            Some(&json!({ "start": "2026-11-20", "end": "2026-11-24" })),
            Some(&json!({ "start": "2026-11-22" })),
        );
        assert_eq!(c.keep, "Keep their date");
        // Text is quoted; long text is named, not repeated.
        let note = property("text", json!({}));
        let c = of_value(&note, Some(&json!("Acme Ltd")), Some(&json!("Acme")));
        assert_eq!(
            said(&c),
            (
                "Changed to \u{201c}Acme Ltd\u{201d} while you were editing.",
                "Keep \u{201c}Acme Ltd\u{201d}",
                "Use \u{201c}Acme\u{201d}",
            )
        );
        let c = of_value(
            &note,
            Some(&json!("A much longer note than a button holds")),
            Some(&json!("x")),
        );
        assert_eq!(c.keep, "Keep their text");
        // A title, and a body.
        assert_eq!(
            said(&of_title("Website B", "Website A")),
            (
                "Renamed to \u{201c}Website B\u{201d} while you were editing. Yours stays in the history.",
                "Keep \u{201c}Website B\u{201d}",
                "Use \u{201c}Website A\u{201d}",
            )
        );
        let body = of_text("# Plan\n\nTheirs.");
        assert_eq!(
            said(&body),
            (
                "Changed by someone else while you were editing. Yours stays in the history either way.",
                "Keep theirs",
                "Use mine"
            )
        );
        assert_eq!(body.theirs.as_deref(), Some("# Plan\n\nTheirs."));
    }
}
