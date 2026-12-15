//! The trash: what was deleted, listed by what was deleted itself (a page lists once, with what
//! went with it). Each item restores as one batch, or is deleted for good after a second click
//! in its "…" menu.
//!
//! The app supplies the items (only batch roots) and the base of two routes:
//! `POST {base}/{id}/restore` and `POST {base}/{id}/purge`. No script: the "…" menu is a
//! native popover and the confirmation a `<details>`.

use oxidt_notes_core::Id;
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::notes_text::t;

/// What was deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashKind {
    Page,
    Database,
    Row,
}

/// One batch in the trash, by its root.
pub struct TrashItem {
    pub id: Id,
    pub kind: TrashKind,
    /// Shown as "Untitled" when empty.
    pub title: String,
    /// When it was deleted, as the app shows times ("Today 14:05").
    pub deleted: String,
    /// The pages and databases deleted with it.
    pub inside: usize,
    /// A row's database name.
    pub database: Option<String>,
}

/// The trash's items, newest first, or "Nothing in the trash." Routes are `{base}/{id}/…`;
/// `id` keeps the menus' element ids unique on the page.
#[component]
pub async fn trash_list(cx: &Cx, id: &str, base: &str, items: &[TrashItem]) -> Result<impl View> {
    Ok(view! {
        if items.is_empty() {
            <p class="text-base-content/60">(t(cx, "Nothing in the trash."))</p>
        } else {
            <p class="text-sm text-base-content/60">
                (t(cx, "Restore brings back everything that was deleted with it."))
            </p>
            <ul class="grid gap-1 text-sm">
                for item in items {
                    let title = if item.title.trim().is_empty() {
                        t(cx, "Untitled")
                    } else {
                        item.title.clone()
                    };
                    let place = match (&item.database, item.inside) {
                        (Some(name), _) => t(cx, "Row in {database}").replace(
                            "{database}",
                            name,
                        ),
                        (None, 0) => String::new(),
                        (None, 1) => t(cx, "With 1 page or database inside"),
                        (None, n) => {
                            t(cx, "With {n} pages and databases inside").replace(
                                "{n}",
                                &n.to_string(),
                            )
                        }
                    };
                    let menu = format!("{id}-{}", item.id);
                    <li
                        class="flex items-center gap-3 rounded-field px-2 py-1.5 hover:bg-base-200"
                    >
                        <span class="text-base-content/50">
                            if item.kind == TrashKind::Database {
                                icon(data: oxidt_icons::DATABASE)
                            } else {
                                icon(data: oxidt_icons::PAGE)
                            }
                        </span>
                        <span class="grid min-w-0 flex-1">
                            <span class="truncate">(title)</span>
                            <span class="text-xs text-base-content/55">
                                (t(cx, "Deleted {date}").replace("{date}", &item.deleted))
                                if !place.is_empty() {
                                    " · "
                                    (place)
                                }
                            </span>
                        </span>
                        <form
                            method="post"
                            action=(format!("{base}/{}/restore", item.id))
                        >
                            <button type="submit" class="btn btn-ghost btn-sm">
                                icon(data: oxidt_icons::RESTORE)
                                (t(cx, "Restore"))
                            </button>
                        </form>
                        <button
                            type="button"
                            popovertarget=(&menu)
                            style=(format!("anchor-name: --{menu}"))
                            aria-label=(t(cx, "More actions"))
                            title=(t(cx, "More actions"))
                            class="btn btn-ghost btn-sm btn-square"
                        >
                            icon(data: oxidt_icons::MORE)
                        </button>
                        <div
                            id=(&menu)
                            popover="auto"
                            style=(format!("position-anchor: --{menu}"))
                            class="popover w-60 text-sm"
                        >
                            <details>
                                <summary
                                    class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 text-error hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                                >
                                    icon(data: oxidt_icons::TRASH)
                                    (t(cx, "Delete forever"))
                                </summary>
                                <form
                                    method="post"
                                    action=(format!("{base}/{}/purge", item.id))
                                    class="grid gap-2 px-2 pt-1"
                                >
                                    <p class="text-xs text-base-content/60">
                                        if item.inside > 0 {
                                            (t(
                                                cx,
                                                "It and everything deleted with it go for good, with their history. This cannot be undone.",
                                            ))
                                        } else {
                                            (t(
                                                cx,
                                                "It goes for good, with its history. This cannot be undone.",
                                            ))
                                        }
                                    </p>
                                    <button type="submit" class="btn btn-error btn-sm">
                                        (t(cx, "Delete forever"))
                                    </button>
                                </form>
                            </details>
                        </div>
                    </li>
                }
            </ul>
        }
    }
    .boxed())
}
