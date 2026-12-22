//! Version history of a page or row, as a dialog: the versions, newest first, and the one
//! picked shown read-only, with "Restore this version" behind a confirmation that says what it
//! replaces. Restoring adds a version; history is never rewritten
//! (`oxidt_notes_core::history`).
//!
//! The app supplies the versions, the picked one, and three addresses: `close` (the page or
//! row), `link` (the same with the dialog open; a version adds `&version={id}`) and `restore`
//! (`POST`, field `version`). The body of the picked version is the app's `child`, so it can be
//! the page's own editor, read-only. Shown without script (`modal-open`); `db_script` opens it
//! as a modal (focus kept inside, Escape closes) and goes to `data-close-href` on close.

use oxidt_notes_core::{
    CellDisplay, Id, Property,
    history::{RowSnapshot, VersionKind, kept, restore_plan},
    value_display_in,
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{Child, View, ViewExt, component, view},
};

use super::db_cell::display_text;
use super::notes_text::{t, t_core, time_zone};

/// One version in the list.
pub struct VersionEntry {
    pub id: Id,
    pub kind: VersionKind,
    /// Who saved it: "You" shows as "you", anything else (an agent's name) as it is.
    pub actor: String,
    /// When, as the app shows times ("Today 14:05").
    pub at: String,
}

/// The version shown: its title, whether it has text (the text itself is the `child`), and a
/// row's snapshot (none for a page).
pub struct VersionShown<'a> {
    pub id: Id,
    pub kind: VersionKind,
    pub title: &'a str,
    pub has_text: bool,
    pub snapshot: Option<&'a RowSnapshot>,
}

/// What restoring a version replaces, in a sentence, with what it leaves alone.
fn replaces(
    cx: &Cx,
    snapshot: Option<&RowSnapshot>,
    properties: &[Property],
) -> (String, Vec<String>) {
    match snapshot {
        None => (
            t(
                cx,
                "Restore this version? It replaces the page's title and text.",
            ),
            Vec::new(),
        ),
        Some(snapshot) => {
            let plan = restore_plan(properties, snapshot);
            let values = plan.values.len();
            (
                if values == 1 {
                    t(
                        cx,
                        "Restore this version? It replaces the title, the text and 1 value.",
                    )
                } else {
                    t(
                        cx,
                        "Restore this version? It replaces the title, the text and {n} values.",
                    )
                    .replace("{n}", &values.to_string())
                },
                plan.skipped.iter().map(|note| t_core(cx, note)).collect(),
            )
        }
    }
}

/// The dialog. `properties` are a row's database's properties today (none for a page).
#[component]
pub async fn version_history(
    cx: &Cx,
    close: &str,
    link: &str,
    restore: &str,
    versions: &[VersionEntry],
    selected: Option<&VersionShown<'_>>,
    #[default] properties: &[Property],
    child: Child<'_>,
) -> Result<impl View> {
    let item = |entry: &VersionEntry| {
        // "by you" is its own text: languages say it differently from "by Claude".
        if entry.actor == "You" {
            t(cx, "{kind} by you")
        } else {
            t(cx, "{kind} by {actor}").replace("{actor}", &entry.actor)
        }
        .replace("{kind}", &t(cx, entry.kind.label()))
    };
    let shown_values: Vec<(String, String)> = selected
        .and_then(|version| version.snapshot)
        .map(|snapshot| {
            properties
                .iter()
                .filter(|p| kept(&p.kind) && snapshot.properties.contains(&p.id))
                .map(|p| {
                    let shown =
                        value_display_in(p, snapshot.values.get(&p.id.to_string()), &time_zone(cx));
                    (
                        p.name.clone(),
                        match shown {
                            CellDisplay::Empty => t(cx, "Empty"),
                            other => display_text(cx, &other),
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    // The newest edit is how it is now: nothing to restore. A conflict copy can be newer and
    // still differ, so it keeps the choice.
    let is_current = selected.is_some_and(|version| {
        versions
            .first()
            .is_some_and(|newest| newest.id == version.id)
            && version.kind != VersionKind::Conflict
    });
    let confirm = selected
        .filter(|_| !is_current)
        .map(|version| replaces(cx, version.snapshot, properties));
    Ok(view! {
        <dialog
            aria-labelledby="history-title"
            data-close-href=(close)
            class="modal modal-open"
        >
            <div class="modal-box grid max-h-[85vh] max-w-3xl gap-3 p-4 text-sm">
                <div class="flex items-center justify-between">
                    <h2 id="history-title" class="font-medium">
                        (t(cx, "Version history"))
                    </h2>
                    <a
                        href=(close)
                        aria-label=(t(cx, "Close"))
                        class="btn btn-ghost btn-sm btn-square"
                    >
                        icon(data: oxidt_icons::CLOSE)
                    </a>
                </div>
                if versions.is_empty() {
                    <p class="text-base-content/60">
                        (t(cx, "No versions yet. The next save makes the first."))
                    </p>
                } else {
                    <div class="grid min-h-0 gap-4 sm:grid-cols-[13rem_minmax(0,1fr)]">
                        <nav
                            aria-label=(t(cx, "Versions"))
                            class="grid max-h-[60vh] content-start overflow-y-auto"
                        >
                            for entry in versions {
                                let current = selected.is_some_and(|v| v.id == entry.id);
                                <a
                                    href=(format!("{link}&version={}", entry.id))
                                    aria-current=(current.then_some("true"))
                                    class=(if current {
                                        "grid rounded-field bg-base-200 px-2 py-1.5"
                                    } else {
                                        "grid rounded-field px-2 py-1.5 hover:bg-base-200"
                                    })
                                >
                                    <span>(&entry.at)</span>
                                    <span
                                        class=(if entry.kind == VersionKind::Conflict {
                                            "text-xs text-warning"
                                        } else {
                                            "text-xs text-base-content/55"
                                        })
                                    >
                                        (item(entry))
                                    </span>
                                </a>
                            }
                        </nav>
                        if let Some(version) = selected {
                            <section
                                aria-label=(t(cx, "This version"))
                                class="grid min-w-0 content-start gap-3"
                            >
                                <p class="font-serif text-2xl font-medium">
                                    (if version.title.is_empty() {
                                        t(cx, "Untitled")
                                    } else {
                                        version.title.to_string()
                                    })
                                </p>
                                if !shown_values.is_empty() {
                                    <dl
                                        class="grid grid-cols-[8rem_minmax(0,1fr)] gap-x-2 gap-y-1"
                                    >
                                        for (name, value) in &shown_values {
                                            <dt class="truncate text-base-content/55">(name)</dt>
                                            <dd
                                                class=(if *value == t(cx, "Empty") {
                                                    "text-base-content/40"
                                                } else {
                                                    ""
                                                })
                                            >
                                                (value)
                                            </dd>
                                        }
                                    </dl>
                                }
                                if version.has_text {
                                    <div
                                        class="max-h-[40vh] overflow-auto rounded-field bg-base-200 px-3 py-2"
                                    >
                                        (child)
                                    </div>
                                } else {
                                    <p class="text-base-content/60">(t(cx, "No text."))</p>
                                }
                                if is_current {
                                    <p class="text-xs text-base-content/60">
                                        (t(cx, "This is how it is now."))
                                    </p>
                                }
                                if let Some((question, notes)) = &confirm {
                                    <details>
                                        <summary class="btn btn-sm w-fit">
                                            (t(cx, "Restore this version"))
                                        </summary>
                                        <form
                                            method="post"
                                            action=(restore)
                                            class="mt-2 grid gap-2"
                                        >
                                            <input
                                                type="hidden"
                                                name="version"
                                                value=(version.id.to_string())
                                            >
                                            <p>(question)</p>
                                            for note in notes {
                                                <p class="text-xs text-base-content/60">(note)</p>
                                            }
                                            <p class="text-xs text-base-content/60">
                                                (t(cx, "The current state stays in the history."))
                                            </p>
                                            <button type="submit" class="btn btn-primary btn-sm w-fit">
                                                (t(cx, "Restore"))
                                            </button>
                                        </form>
                                    </details>
                                }
                            </section>
                        } else {
                            <p class="text-base-content/60">
                                (t(cx, "Pick a version to see it."))
                            </p>
                        }
                    </div>
                }
            </div>
            <a href=(close) class="modal-backdrop" tabindex="-1">(t(cx, "Close"))</a>
        </dialog>
    }
    .boxed())
}
