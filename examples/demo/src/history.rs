//! Version history of pages and rows: the dialog a page's or row's "…" menu opens (the
//! versions, newest first, and one shown read-only with "Restore this version"), and the
//! restore routes. Restoring adds a version; history is never rewritten.

use oxidt_markdown_editor::topcoat::markdown_editor;
use oxidt_notes_core::{Id, Property};
use topcoat::{
    Result,
    context::Cx,
    router::{
        content::Form,
        error::{RouterErrorExt, SeeOther, see_other},
        path_param, route,
    },
    view::{View, attributes, component, view},
};

use crate::components::notes_text::{t, t_date};

use crate::actions::{db_id, noticed_at, one};
use crate::components::version_history::{VersionEntry, VersionShown, version_history};
use crate::store::{self, Version, VersionMeta};
use crate::{pool, store::now};

path_param!(row_id: Id else not_found);
path_param!(page_id: Id else not_found);

/// When a version was saved, for a list: "Today 14:05", "Nov 12, 2025 14:05" (UTC).
pub fn when(millis: i64) -> String {
    let Ok(at) = jiff::Timestamp::from_millisecond(millis) else {
        return String::new();
    };
    let at = at.to_zoned(jiff::tz::TimeZone::UTC);
    let today = jiff::Timestamp::from_millisecond(now())
        .map(|now| now.to_zoned(jiff::tz::TimeZone::UTC).date())
        .ok();
    // In the forms core writes dates in, so `notes_text::t_date` translates them.
    if Some(at.date()) == today {
        at.strftime("Today %H:%M").to_string()
    } else {
        at.strftime("%b %-d, %Y %H:%M").to_string()
    }
}

/// The registry's `version_history` with the demo's versions: the text of the version picked
/// in the page's own editor, read-only, its `[[links]]` as links (a click opens them through
/// `db_script`).
#[component]
pub async fn history_dialog(
    cx: &Cx,
    close: &str,
    link: &str,
    restore: &str,
    versions: &[VersionMeta],
    selected: Option<&Version>,
    properties: &[Property],
    /// The picked version's body as shown: its `[[links]]` as links to their targets'
    /// current titles (`page_links::shown`).
    body: &str,
) -> Result<impl View> {
    let entries: Vec<VersionEntry> = versions
        .iter()
        .map(|meta| VersionEntry {
            id: meta.id,
            kind: meta.kind,
            actor: meta.actor.clone(),
            at: t_date(cx, &when(meta.updated_at)),
        })
        .collect();
    let shown = selected.map(|version| VersionShown {
        id: version.meta.id,
        kind: version.meta.kind,
        title: &version.title,
        has_text: !version.body.is_empty(),
        snapshot: version.snapshot.as_ref(),
    });
    Ok(view! {
        version_history(
            close: close,
            link: link,
            restore: restore,
            versions: &entries,
            selected: shown.as_ref(),
            properties: properties,
            <div data-page-links="/links" style="--md-editor-min-height: 0">
                markdown_editor(
                    value: body,
                    attrs: attributes! {
                        readonly="readonly"
                        aria-label=(t(cx, "Text of this version"))
                        class="w-full resize-none bg-transparent leading-7 outline-none"
                    }
                )
            </div>
        )
    })
}

/// Restores a row to a version.
#[route(POST "/db/{db_id}/rows/{row_id}/restore")]
pub async fn restore_row(cx: &Cx, Form(fields): Form<Vec<(String, String)>>) -> Result<SeeOther> {
    let (db, row) = (*db_id(cx)?, *row_id(cx)?);
    let version: Id = one(&fields, "version").parse().ok().ok_or_not_found()?;
    let skipped = store::restore_row(pool(), db, row, version)
        .await?
        .ok_or_not_found()?;
    let mut message = "Restored. The state before it stays in the history.".to_owned();
    for note in skipped {
        message.push(' ');
        message.push_str(&note);
    }
    Ok(noticed_at(&format!("/db/{db}?row={row}"), &message))
}

/// Restores a page to a version.
#[route(POST "/p/{page_id}/restore")]
pub async fn restore_page(cx: &Cx, Form(fields): Form<Vec<(String, String)>>) -> Result<SeeOther> {
    let page = *page_id(cx)?;
    let version: Id = one(&fields, "version").parse().ok().ok_or_not_found()?;
    if !store::restore_page(pool(), page, version).await? {
        return Ok(see_other(format!("/p/{page}")));
    }
    Ok(noticed_at(
        &format!("/p/{page}"),
        "Restored. The state before it stays in the history.",
    ))
}
