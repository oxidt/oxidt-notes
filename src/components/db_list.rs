use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    CellDisplay, DatabaseRow, DatabaseView, Id, Member, NumberFormats, Property, PropertyKind,
    RelatedPage, cell_display_in, view_properties,
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

/// For a caller that passes no rollup number formats.
static NO_FORMATS: std::sync::LazyLock<NumberFormats> =
    std::sync::LazyLock::new(NumberFormats::new);
use super::db_cell::db_cell;
use super::notes_text::{t, time_zone};

/// A line: its link, its title, and the shown values with their property names.
type Line = (String, String, Vec<(String, CellDisplay)>);

/// A list view, as in Notion: one line per row with its title, and the view's card
/// properties as compact values at the right; a click opens `{row_href}{row id}`. A "New row"
/// line at the end posts to `{base}/rows` (`data-new-row`: `db_script` opens the new row with
/// the cursor in its title); an empty view whose filter hides every row offers to clear it
/// (`{base}/views/{view}/filter/clear`). Pass rows already filtered, sorted and computed;
/// `number_formats` gives rollups the format of the numbers they read.
#[component]
pub async fn db_list(
    cx: &Cx,
    base: &str,
    properties: &[Property],
    view: &DatabaseView,
    rows: &[DatabaseRow],
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    row_href: &str,
    #[default] number_formats: Option<&NumberFormats>,
) -> Result<impl View> {
    let formats = number_formats.unwrap_or(&NO_FORMATS);
    let shown: Vec<&Property> = view_properties(properties, view)
        .into_iter()
        .filter(|p| p.kind != PropertyKind::Title)
        .collect();
    let lines: Vec<Line> = rows
        .iter()
        .map(|row| {
            let values = shown
                .iter()
                .map(|p| {
                    (
                        p.name.clone(),
                        cell_display_in(p, row, people, related_pages, formats, &time_zone(cx)),
                    )
                })
                .filter(|(_, display)| *display != CellDisplay::Empty)
                .collect();
            (format!("{row_href}{}", row.id), row.title.clone(), values)
        })
        .collect();
    let new_action = format!("{base}/rows");
    // An empty view with filter rules says so, and offers to clear them.
    let filtered = !view.config.filter.children.is_empty();
    let clear_action = format!("{base}/views/{}/filter/clear", view.id);
    Ok(view! {
        <ul class="grid grid-cols-[minmax(0,1fr)]">
            for (href, title, values) in &lines {
                <li class="border-b border-base-300">
                    <a
                        href=(href)
                        class="flex min-h-10 flex-wrap items-center gap-x-3 gap-y-1 px-2 py-1.5 text-sm hover:bg-base-200/60"
                    >
                        <span class="text-base-content/50">
                            icon(data: oxidt_icons::PAGE)
                        </span>
                        if title.is_empty() {
                            <span
                                class="min-w-0 flex-1 truncate font-medium text-base-content/40"
                            >
                                (t(cx, "Untitled"))
                            </span>
                        } else {
                            <span class="min-w-0 flex-1 truncate font-medium">
                                (title)
                            </span>
                        }
                        // Beside the title, which keeps some room; on phones on a second line,
                        // under it.
                        <span
                            class="flex max-w-[70%] shrink-0 flex-wrap items-center gap-x-3 gap-y-1 text-xs text-base-content/70 max-sm:max-w-full max-sm:basis-full max-sm:ps-7"
                        >
                            for (label, display) in values {
                                <span title=(label) class="flex items-center">
                                    db_cell(display: display, plain: true)
                                </span>
                            }
                        </span>
                    </a>
                </li>
            }
            if lines.is_empty() {
                <li
                    class="border-b border-base-300 px-2 py-2 text-sm text-base-content/60"
                >
                    if filtered {
                        <form
                            method="post"
                            action=(&clear_action)
                            class="flex flex-col items-center gap-2 py-4 text-center"
                        >
                            (t(cx, "No rows match this view's filter."))
                            <button type="submit" class="btn btn-sm max-sm:btn-md">
                                (t(cx, "Clear the filter"))
                            </button>
                        </form>
                    } else {
                        <p class="py-4 text-center">(t(cx, "No rows yet."))</p>
                    }
                </li>
            }
            <li>
                <form
                    method="post"
                    action=(&new_action)
                    data-json=""
                    data-new-row=(row_href)
                >
                    <button
                        type="submit"
                        class="flex h-9 w-full cursor-pointer items-center gap-2 px-2 text-sm text-base-content/50 hover:bg-base-200 hover:text-base-content"
                    >
                        icon(data: oxidt_icons::ADD)
                        (t(cx, "New row"))
                    </button>
                </form>
            </li>
        </ul>
    }
    .boxed())
}
