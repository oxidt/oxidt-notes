//! The demo's translator, the one its copy of `notes_text` calls: German when the
//! `oxidt_locale` cookie says `de` (as Cadence reads it), else English. The catalogs are the
//! registry's `locales/de/notes.json` and the demo's own `locales/de/demo.json`, English key
//! to German, as Cadence's `locales/de/<area>.json` are.

use std::{collections::HashMap, sync::OnceLock};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use topcoat::{context::Cx, router::request};

/// Whether the request asked for German.
pub fn german(cx: &Cx) -> bool {
    request::try_headers(cx).is_some_and(is_german)
}

fn is_german(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|cookies| cookies.split(';'))
        .any(|cookie| cookie.trim() == "oxidt_locale=de")
}

fn catalog() -> &'static HashMap<String, String> {
    static CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut all: HashMap<String, String> =
            serde_json::from_str(include_str!("../../../locales/de/notes.json"))
                .expect("the registry's German catalog is valid JSON");
        let demo: HashMap<String, String> =
            serde_json::from_str(include_str!("../locales/de/demo.json"))
                .expect("the demo's German catalog is valid JSON");
        all.extend(demo);
        all
    })
}

/// `english` for this request: the German from the catalogs, or the English when there is none.
pub fn t(cx: &Cx, english: &str) -> String {
    if german(cx) {
        catalog()
            .get(english)
            .cloned()
            .unwrap_or_else(|| english.to_owned())
    } else {
        english.to_owned()
    }
}

/// `GET /locale/{en|de}`: sets the cookie and goes back where the switch was.
pub async fn switch(
    axum::extract::Path(locale): axum::extract::Path<String>,
    headers: HeaderMap,
) -> (StatusCode, [(header::HeaderName, HeaderValue); 2]) {
    let locale = if locale == "de" { "de" } else { "en" };
    let back = headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok())
        .and_then(|referer| url::Url::parse(referer).ok())
        .map_or_else(
            || "/".to_owned(),
            |url| {
                format!(
                    "{}{}",
                    url.path(),
                    url.query().map(|q| format!("?{q}")).unwrap_or_default()
                )
            },
        );
    let cookie = format!("oxidt_locale={locale}; Path=/; Max-Age=31536000; SameSite=Lax");
    (
        StatusCode::SEE_OTHER,
        [
            (
                header::LOCATION,
                HeaderValue::from_str(&back).unwrap_or(HeaderValue::from_static("/")),
            ),
            (
                header::SET_COOKIE,
                HeaderValue::from_str(&cookie).expect("an ASCII cookie"),
            ),
        ],
    )
}

/// A message that travelled as English (a refusal from core or from the demo, through
/// `?error=`, `?notice=` or a JSON answer), for this request: a catalog key as it is, else
/// one of core's templates (`notes_text::t_core`), else unchanged. Applied where a message is
/// shown, so the address and the agent tools keep the English.
pub fn say(cx: &Cx, english: &str) -> String {
    let exact = t(cx, english);
    if exact != english {
        return exact;
    }
    let mut templates = oxidt_notes_core::text::templates();
    templates.extend(TEMPLATES.iter().map(|template| (*template).to_owned()));
    oxidt_notes_core::text::translate_among(english, &templates, &|key| t(cx, key))
}

/// The demo's own messages that carry values and travel as English.
const TEMPLATES: [&str; 3] = [
    "The view is invalid: {field}.",
    "A database has room for {MAX_VIEWS} views.",
    "A view sorts by at most {MAX_SORTS} properties.",
];
