//! The gallery's copy of the registry's `notes_text`, edited once to translate.
//!
//! The words the components show, through the app's translator.
//!
//! Every text a person can see in an oxidt-notes component goes through [`t`]: labels,
//! buttons, placeholders, `aria-label`s, titles, confirmations, notices and the script's
//! messages. As installed it returns the English as is. To translate, edit this file once to
//! call the app's own translator, keyed by the English text (Cadence:
//! `crate::i18n::Tr::new(cx).t(english)`). `topcoat ui add` keeps an edited file; only
//! `--overwrite` replaces it, so re-apply the edit after one.
//!
//! A text with values is a template: translate it, then put the values in, as
//! `t(cx, "Created {name}").replace("{name}", name)`. Singular and plural are separate texts.
//! Texts made by `oxidt-notes-core` go through [`t_core`], [`t_date`] and [`t_number`], which call `t`
//! with core's templates; edit only `t`.

use topcoat::context::Cx;

/// The text a person sees for `english`.
pub fn t(cx: &Cx, english: &str) -> String {
    // The gallery's edit: German with `?lang=de`, from the registry's catalog.
    static CATALOG: std::sync::OnceLock<std::collections::HashMap<String, String>> =
        std::sync::OnceLock::new();
    let german = topcoat::router::request::try_uri(cx)
        .and_then(|uri| uri.query())
        .is_some_and(|query| query.split('&').any(|pair| pair == "lang=de"));
    if !german {
        return english.to_owned();
    }
    CATALOG
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../locales/de/notes.json"))
                .expect("the German catalog is valid JSON")
        })
        .get(english)
        .cloned()
        .unwrap_or_else(|| english.to_owned())
}

/// A text `oxidt-notes-core` made (a refusal, a conflict note, a filter rule, a reason),
/// through [`t`]: core's English is matched to the template it was made from
/// (`oxidt_notes_core::text`), which is the catalog key. Leave it as it is.
pub fn t_core(cx: &Cx, english: &str) -> String {
    oxidt_notes_core::text::translate(english, &|key| t(cx, key))
}

/// A date or time core wrote (`CellDisplay::Date`), through [`t`]: month names and "Today"
/// are catalog keys ("Nov {day}, {year}"). Leave it as it is.
pub fn t_date(cx: &Cx, english: &str) -> String {
    oxidt_notes_core::text::translate_date(english, &|key| t(cx, key))
}

/// The marks this request's reader writes numbers with, read from the catalog through [`t`]
/// (`NumberStyle::KEYS`: German translates `1,234.5` as `1.234,5`). A form a person filled
/// is read with it (`value_from_form_in`, `filter_value_in`). Leave it as it is, or return
/// your own style here.
pub fn number_style(cx: &Cx) -> oxidt_notes_core::numbers::NumberStyle {
    oxidt_notes_core::numbers::NumberStyle::from_catalog(&|key| t(cx, key))
}

/// A number core wrote in English (`CellDisplay::Number`, an edit field's text: `€1,234.50`,
/// `20%`) in the reader's marks (`1.234,50 €`, `20 %`). This is the one place numbers are
/// shown through: an app with its own number formatter can call it here instead.
pub fn t_number(cx: &Cx, english: &str) -> String {
    oxidt_notes_core::numbers::localize(english, &number_style(cx))
}

/// The zone this request's reader is in: cells show their times there, and "Today" is the day
/// there. As installed it is UTC. Return your reader's zone here, the one you give
/// `QueryContext`, so a cell shows the day it filters by.
pub fn time_zone(cx: &Cx) -> oxidt_notes_core::TimeZone {
    let _ = cx;
    oxidt_notes_core::TimeZone::UTC
}
