//! The texts this crate makes for people, for an app that translates them.
//!
//! Every sentence and label the crate returns is English, built from one of [`templates`]:
//! refusals, conflict and restore wording, unreadable reasons, formula errors, filter and
//! sort words, version kinds and date words. Agents read them as they are. An app that
//! shows them to people in another language passes each through [`translate`] with its own
//! translator, at the moment it shows it: `translate` finds the template the English was
//! made from, translates the template (the catalog key) and puts the values back. So a
//! message that travelled as English (a JSON answer, `?error=` in a redirect) is translated
//! where it arrives, and nothing that reads the English (tests, agents) changes.
//!
//! A template's `{…}` parts are values: names, numbers, people's text. They are put back as
//! they are, never translated.

/// The crate's sentences, as they are made (`{0}`, `{1}`: values in order).
const SENTENCES: &[&str] = &[
    "Keep their tags",
    "Use your tags",
    "Keep their date",
    "Use your date",
    "Keep their number",
    "Use your number",
    "Keep their choice",
    "Use your choice",
    "Keep their text",
    "Use your text",
    "Keep their title",
    "Use your title",
    "Changed to “{0}” while you were editing.",
    "Keep “{words}”",
    "Use “{words}”",
    "Keep “{theirs}”",
    "Use “{mine}”",
    "Keep {words}",
    "Use {words}",
    "Renamed to “{0}” while you were editing. Yours stays in the history.",
    "A title can have at most {0} characters.",
    "An icon is a single emoji.",
    "The page is too long.",
    "That page does not exist.",
    "Only a page can hold other pages.",
    "A page cannot move into itself or into a page inside it.",
    "Pages can nest at most {0} levels deep.",
    "No {0}",
    "Keep it ticked",
    "Keep it unticked",
    "Untick it",
    "Tick it",
    "Cleared while you were editing.",
    "Changed to {0} while you were editing.",
    "Leave it empty",
    "Keep {0}",
    "Clear it",
    "Use {0}",
    "Cleared by someone else while you were editing. Yours stays in the history either way.",
    "Changed by someone else while you were editing. Yours stays in the history either way.",
    "Keep theirs",
    "Use mine",
    "Pick a number format.",
    "Pick a currency, or type its three-letter code, like SEK.",
    "A unit has up to {0} characters and does not start with a digit, like h or kg.",
    "Pick 0 to {0} decimal places.",
    "This property has no options.",
    "That option no longer exists.",
    "An option needs a name of up to {MAX_NAME_CHARS} characters.",
    "There is already an option named \"{name}\".",
    "A property has room for {MAX_OPTIONS} options.",
    "Only a status has groups.",
    "A status keeps at least one To-do option.",
    "Its limit is set on the other side of the pair.",
    "A row links {most} rows. Unlink all but one in each row first.",
    "The condition needs a value.",
    "The condition needs a number.",
    "The condition needs true or false.",
    "Invalid cursor. Run the query again without a cursor.",
    "The cursor is too large. Sort by shorter values.",
    "Keep it under {MAX_TEXT_CHARS} characters.",
    "Enter a number, like 12 or 0.5.",
    "Keep the link under {MAX_URL_CHARS} characters.",
    "Enter a link that starts with http:// or https://.",
    "Keep the address under {MAX_EMAIL_CHARS} characters.",
    "Enter an email address, like name@example.com.",
    "Keep the number under {MAX_PHONE_CHARS} characters.",
    "Enter a phone number, like +49 761 123456.",
    "Pick one of the options.",
    "Link one row at most.",
    "Link up to {MAX_LINKS} rows, each once.",
    "Pick one at most.",
    "Pick up to {MAX_LINKS}, each once.",
    "Pick up to {MAX_CELL_ITEMS} of the options, each once.",
    "Give both ends as dates, or both with a time.",
    "The end date is before the start date.",
    "Enter a date, like 2026-11-20.",
    "This field does not take that value.",
    "A list holds one type: found {0} and {1}.",
    "Unknown name `{name}`. Use prop(\"Name\") for a property.",
    "The condition of {what}",
    "Both results of {what} need the same type: found {0} and {1}.",
    "Unknown function `{name}`.",
    "Unknown unit \"{unit}\". Use one of: {0}.",
    "The condition of `ifs`",
    "Every result of `ifs` needs the same type: found {0} and {1}.",
    "Expected a variable name (letters, no quotes).",
    "The test of `{0}` needs true/false, found {1}.",
    "Argument {0} of `{name}` needs {1}, found {2}.",
    "Argument {0} of `{name}` needs a list, found {1}.",
    "The date is out of range.",
    "Formulas took too long for this database. Simplify them.",
    "The result is not a finite number.",
    "The text is longer than 10,000 characters.",
    "A list in this formula has more than 1,000 items.",
    "This formula needs more than 2,000 steps for this row.",
    "Division by zero.",
    "This function needs a test.",
    "This number is too large.",
    "Unexpected `{0}`.",
    "Unknown escape `\\{other}`. Use \\\", \\\\ or \\n.",
    "This text has no closing `\"`.",
    "Unexpected {0} after the end of the formula.",
    "This formula is nested too deeply (at most {MAX_DEPTH} levels).",
    "Expected `{0}` {after}, found {1}.",
    "This formula is too long (at most {MAX_NODES} parts).",
    "Expected a function name after `.`, found {0}.",
    "Expected a value, found {0}.",
    "Formulas cannot read {0} properties yet.",
    "Conflict copy",
    "Its settings could not be read; it shows the default settings until it is changed.",
    "Its type \"{shown}\" is not one this app knows.",
    "Its settings are not valid JSON.",
    "Its id is not valid.",
    "Its settings do not fit a {0} property.",
    "Not started",
    "{name} (copy)",
    "In progress",
    "The formula was not saved: {0}",
    "A property needs a name.",
    "Unknown property type.",
    "Pick the database to link to.",
    "Pick what the reference points at.",
    "Pick what the rollup calculates.",
    "The property is invalid: {field}.",
    "That rollup does not fit its relation and property.",
    "Pick a date and a time format.",
    "Pick a type.",
    "Those settings do not fit this property.",
    "Unknown option change.",
];

/// Short words the crate returns on their own or inside a sentence it builds.
const WORDS: &[&str] = &[
    "ascending",
    "descending",
    "ticked",
    "not ticked",
    "Edited",
    "Restored",
    "Conflict copy",
    "Today",
    "Tomorrow",
    "Yesterday",
    "empty",
    "not valid",
    "error: {message}",
];

/// The English month abbreviations dates are written with ("Nov 20, 2026").
pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A date or time this crate wrote ([`crate::CellDisplay::Date`]) through `tr`: each end of
/// a range on its own.
#[must_use]
pub fn translate_date(english: &str, tr: &dyn Fn(&str) -> String) -> String {
    english
        .split(" → ")
        .map(|end| translate(end, tr))
        .collect::<Vec<_>>()
        .join(" → ")
}

/// Every template a text from this crate is made from: the keys of a catalog.
#[must_use]
pub fn templates() -> Vec<String> {
    let mut all: Vec<String> = SENTENCES
        .iter()
        .chain(WORDS)
        .map(|t| (*t).to_owned())
        .collect();
    for operator in crate::FilterOperator::ALL {
        let label = operator.label();
        all.push(label.to_owned());
        all.push(format!("{{property}} {label} {{value}}"));
        all.push(format!("{{property}} {label}"));
    }
    for day in ["Today", "Tomorrow", "Yesterday"] {
        all.push(format!("{day} {{time}}"));
    }
    for month in MONTHS {
        all.push(format!("{month} {{day}}, {{year}}"));
        all.push(format!("{month} {{day}}, {{year}} {{time}}"));
    }
    all.sort();
    all.dedup();
    all
}

/// The parts of a template: literal text and value names, alternating, starting with text.
fn parts(template: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut texts, mut names) = (Vec::new(), Vec::new());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        texts.push(&rest[..open]);
        names.push(&rest[open + 1..open + close]);
        rest = &rest[open + close + 1..];
    }
    texts.push(rest);
    (texts, names)
}

/// The values of `english` read against `texts` (literal parts), or `None` when it was not
/// made from them. Values are as short as the literal parts allow.
fn values<'a>(english: &'a str, texts: &[&str]) -> Option<Vec<&'a str>> {
    let rest = english.strip_prefix(texts[0])?;
    if texts.len() == 1 {
        return rest.is_empty().then(Vec::new);
    }
    let mut from = 0;
    while let Some(found) = rest[from..].find(texts[1]).map(|at| at + from) {
        let value = &rest[..found];
        if !value.is_empty()
            && let Some(mut more) = values(&rest[found..], &texts[1..])
        {
            more.insert(0, value);
            return Some(more);
        }
        if texts[1].is_empty() {
            break;
        }
        from = found + 1;
        while !rest.is_char_boundary(from) {
            from += 1;
        }
    }
    // The last value runs to the end.
    (texts.len() == 2 && texts[1].is_empty() && !rest.is_empty()).then(|| vec![rest])
}

/// `english` (a text this crate made) for people, through `tr`, the app's translator keyed by
/// the English template. A text that matches no template is returned as it is: it is not the
/// crate's (a name, someone's value). "Name: reason" is read as a name and a reason.
#[must_use]
pub fn translate(english: &str, tr: &dyn Fn(&str) -> String) -> String {
    translate_among(english, &templates(), tr)
}

/// [`translate`] against `templates`: an app's own beside the crate's, for messages that
/// travel as English too (a redirect's `?error=`).
#[must_use]
pub fn translate_among(english: &str, templates: &[String], tr: &dyn Fn(&str) -> String) -> String {
    let mut best: Option<(usize, String, Vec<&str>)> = None;
    for template in templates.iter().cloned() {
        let (texts, names) = parts(&template);
        let Some(found) = values(english, &texts) else {
            continue;
        };
        if found.len() != names.len() {
            continue;
        }
        let literal: usize = texts.iter().map(|text| text.len()).sum();
        if best.as_ref().is_none_or(|(most, ..)| literal > *most) {
            best = Some((literal, template, found));
        }
    }
    match best {
        Some((_, template, found)) => {
            let (_, names) = parts(&template);
            let mut text = tr(&template);
            for (name, value) in names.iter().zip(found) {
                text = text.replacen(&format!("{{{name}}}"), value, 1);
            }
            text
        }
        None => match english.split_once(": ") {
            Some((name, reason)) => format!("{name}: {}", translate_among(reason, templates, tr)),
            None => english.to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn german(template: &str) -> String {
        match template {
            "Enter a number, like 12 or 0.5." => "Gib eine Zahl ein, etwa 12 oder 0,5.".into(),
            "Nov {day}, {year} {time}" => "{day}. Nov. {year}, {time}".into(),
            "Today" => "Heute".into(),
            "{property} is more than {value}" => "{property} ist größer als {value}".into(),
            "Keep {0}" => "{0} behalten".into(),
            other => other.to_owned(),
        }
    }

    #[test]
    fn a_text_is_translated_by_its_template_and_keeps_its_values() {
        assert_eq!(
            translate("Enter a number, like 12 or 0.5.", &german),
            "Gib eine Zahl ein, etwa 12 oder 0,5."
        );
        assert_eq!(
            translate("Hours: Enter a number, like 12 or 0.5.", &german),
            "Hours: Gib eine Zahl ein, etwa 12 oder 0,5."
        );
        assert_eq!(
            translate("Nov 20, 2026 07:33", &german),
            "20. Nov. 2026, 07:33"
        );
        assert_eq!(translate("Today", &german), "Heute");
        assert_eq!(
            translate("Hours is more than 16 h", &german),
            "Hours ist größer als 16 h"
        );
        assert_eq!(translate("Keep Done", &german), "Done behalten");
        // People's text is not the crate's: it stays.
        assert_eq!(translate("Today's plan", &german), "Today's plan");
    }

    #[test]
    fn untranslated_texts_read_as_before() {
        let english = |template: &str| template.to_owned();
        for text in [
            "Enter a number, like 12 or 0.5.",
            "Hours: Pick one of the options.",
            "Renamed to Plan B while you were editing. Yours stays in the history.",
            "Nov 9, 2026",
            "Status is not empty",
        ] {
            assert_eq!(translate(text, &english), text);
        }
    }

    #[test]
    fn every_template_reads_back_as_itself() {
        let english = |template: &str| template.to_owned();
        for template in templates() {
            let (texts, names) = parts(&template);
            let sample: String = texts
                .iter()
                .enumerate()
                .map(|(i, text)| format!("{text}{}", names.get(i).map_or("", |_| "X")))
                .collect();
            assert!(values(&sample, &texts).is_some(), "{template}");
            let _ = translate(&sample, &english);
        }
    }

    /// The template a format string in the source makes: `{}` numbered, `{name:…}` named.
    fn normalized(literal: &str) -> String {
        let (mut out, mut index, mut rest) = (String::new(), 0, literal);
        while let Some(open) = rest.find('{') {
            let Some(close) = rest[open..].find('}') else {
                break;
            };
            out.push_str(&rest[..open]);
            let inner = rest[open + 1..open + close]
                .split(':')
                .next()
                .unwrap_or_default();
            if inner.is_empty() {
                out.push_str(&format!("{{{index}}}"));
                index += 1;
            } else {
                out.push_str(&format!("{{{inner}}}"));
            }
            rest = &rest[open + close + 1..];
        }
        out.push_str(rest);
        out
    }

    /// Every sentence in the crate's sources (outside the agent contract, which stays English)
    /// is a template, so a new one cannot reach people untranslatable.
    #[test]
    fn every_sentence_in_the_sources_is_a_template() {
        let all = templates();
        let mut missing = Vec::new();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut dirs = vec![std::path::PathBuf::from(root)];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path.to_string_lossy().into_owned();
                if path.is_dir() {
                    if !name.ends_with("/agent") {
                        dirs.push(path);
                    }
                    continue;
                }
                if !name.ends_with(".rs")
                    || name.ends_with("tests.rs")
                    || name.ends_with("/text.rs")
                {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                let code = source.split("#[cfg(test)]").next().unwrap_or_default();
                for line in code.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("//")
                        || trimmed.starts_with("#[")
                        || trimmed.contains("assert")
                    {
                        continue;
                    }
                    let mut rest = line;
                    while let Some(open) = rest.find('"') {
                        let after = &rest[open + 1..];
                        let mut end = None;
                        let mut escaped = false;
                        for (at, c) in after.char_indices() {
                            if escaped {
                                escaped = false;
                            } else if c == '\\' {
                                escaped = true;
                            } else if c == '"' {
                                end = Some(at);
                                break;
                            }
                        }
                        let Some(end) = end else { break };
                        let literal = after[..end].replace("\\\"", "\"").replace("\\\\", "\\");
                        let literal = literal.as_str();
                        if literal.starts_with(|c: char| c.is_ascii_uppercase())
                            && (literal.contains(' ') || literal.ends_with('.'))
                            && !all.contains(&normalized(literal))
                        {
                            missing.push(format!("{name}: {literal}"));
                        }
                        rest = &after[end + 1..];
                    }
                }
            }
        }
        assert!(
            missing.is_empty(),
            "sentences that are not templates:\n{}",
            missing.join("\n")
        );
    }
}

#[cfg(test)]
mod dump {
    /// `NOTES_DUMP_TEMPLATES=path cargo test -p oxidt-notes-core dump_templates` writes the keys.
    #[test]
    fn dump_templates() {
        if let Ok(path) = std::env::var("NOTES_DUMP_TEMPLATES") {
            std::fs::write(path, super::templates().join("\n")).unwrap();
        }
    }
}
