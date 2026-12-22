use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    CellDisplay, DatabaseRow, DatabaseView, Id, Member, NumberFormats, Property, PropertyKind,
    RelatedPage,
    board::{Board, BoardColumn, moved},
    cell_display_in, view_properties,
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::db_cell::{db_cell, tag_class};
use super::notes_text::{t, time_zone};

/// For a caller that passes no rollup number formats.
static NO_FORMATS: std::sync::LazyLock<NumberFormats> =
    std::sync::LazyLock::new(NumberFormats::new);
use super::db_field::field_name;

/// A board view, as in Notion: one column per group of `board` (from
/// `oxidt_notes_core::board::columns`), cards with the title and the view's card properties,
/// a "New" at the foot of each column, and the hidden columns listed after the last. All form
/// POSTs and native popovers, no script.
///
/// `rows` are the rows `board` was made from and `group` is its property
/// (`board.property`). A card opens `{row_href}{row id}`. `id`
/// prefixes the popover ids. The forms post to:
///
/// - `{base}/rows`: a new row, with the column's value as the field
///   `db_field::field_name(property)` (none for the "No …" column);
/// - `{base}/rows/{row}/cells/{property}`: move a card, as a cell save; its fields come from
///   `board::moved`. Each card's "…" menu holds one such form per other column, marked
///   `data-move-to="{group}"` (empty for "No …"), and each column is a `[data-column]` with
///   the same value, for a script that adds drag and drop;
/// - `{view_action}`: `action=hide_group` or `show_group`, with `group` (empty for "No …").
///
/// `number_formats` gives rollups the format of the numbers they read.
#[component]
pub async fn db_board(
    cx: &Cx,
    id: &str,
    base: &str,
    view_action: &str,
    board: &Board,
    group: &Property,
    view: &DatabaseView,
    rows: &[DatabaseRow],
    properties: &[Property],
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
    // An empty board whose filter hides every row says so, as a table and a list do.
    let unmatched = rows.is_empty() && !view.config.filter.children.is_empty();
    let clear_action = format!("{view_action}/filter/clear");
    Ok(view! {
        if unmatched {
            <form
                method="post"
                action=(&clear_action)
                class="flex flex-wrap items-center gap-2 pt-3 text-sm text-base-content/60"
            >
                (t(cx, "No rows match this view's filter."))
                <button type="submit" class="btn btn-ghost btn-xs">
                    (t(cx, "Clear the filter"))
                </button>
            </form>
        }
        <div data-board="" class="flex items-start gap-3 overflow-x-auto pt-3 pb-4">
            for column in &board.columns {
                board_column(
                    id: id,
                    base: base,
                    view_action: view_action,
                    column: column,
                    targets: &board.targets,
                    group: group,
                    shown: &shown,
                    rows: rows,
                    people: people,
                    related_pages: related_pages,
                    formats: formats,
                    row_href: row_href
                )
            }
            if !board.hidden.is_empty() {
                <section
                    aria-label=(t(cx, "Hidden columns"))
                    class="w-56 shrink-0 text-sm"
                >
                    <h3 class="px-1 py-1.5 text-xs text-base-content/60">
                        (t(cx, "Hidden columns"))
                    </h3>
                    <ul class="grid">
                        for column in &board.hidden {
                            <li>
                                <form method="post" action=(view_action)>
                                    <input type="hidden" name="action" value="show_group">
                                    <input
                                        type="hidden"
                                        name="group"
                                        value=(column.group.clone().unwrap_or_default())
                                    >
                                    <button
                                        type="submit"
                                        aria-label=(t(cx, "Show {name}").replace(
                                            "{name}",
                                            &column.name,
                                        ))
                                        class="flex w-full cursor-pointer items-center justify-between gap-2 rounded-field px-1 py-1.5 hover:bg-base-200"
                                    >
                                        <span class=(tag_class(column.color))>(&column.name)</span>
                                        <span class="text-xs text-base-content/60">
                                            (column.rows.len())
                                        </span>
                                    </button>
                                </form>
                            </li>
                        }
                    </ul>
                </section>
            }
        </div>
    }
    .boxed())
}

/// One column: its name and count, a "…" to hide it, the cards, and "New".
#[component]
async fn board_column(
    cx: &Cx,
    id: &str,
    base: &str,
    view_action: &str,
    column: &BoardColumn,
    targets: &[(Option<String>, String)],
    group: &Property,
    shown: &[&Property],
    rows: &[DatabaseRow],
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    row_href: &str,
    formats: &NumberFormats,
) -> Result<impl View> {
    let value = column.group.clone().unwrap_or_default();
    let menu = format!(
        "{id}-col-{}",
        if value.is_empty() { "none" } else { &value }
    );
    let new_action = format!("{base}/rows");
    Ok(view! {
        <section
            data-column=(&value)
            aria-label=(&column.name)
            class="group/column flex w-64 shrink-0 flex-col gap-1.5 rounded-box p-1 transition-colors data-[over]:bg-base-200"
        >
            <header class="flex h-8 items-center gap-2 px-1">
                <span class=(tag_class(column.color))>(&column.name)</span>
                <span class="text-xs text-base-content/60">(column.rows.len())</span>
                <button
                    type="button"
                    popovertarget=(&menu)
                    style=(format!("anchor-name: --{menu}"))
                    aria-label=(t(cx, "{name} column options").replace(
                        "{name}",
                        &column.name,
                    ))
                    class="btn btn-ghost btn-xs btn-square [@media(pointer:coarse)]:size-10 ms-auto font-normal text-base-content/60 opacity-0 group-hover/column:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
                >
                    icon(data: oxidt_icons::MORE)
                </button>
                <div
                    id=(&menu)
                    popover="auto"
                    style=(format!("position-anchor: --{menu}"))
                    class="popover w-48 text-sm"
                >
                    <form method="post" action=(view_action)>
                        <input type="hidden" name="action" value="hide_group">
                        <input type="hidden" name="group" value=(&value)>
                        <button
                            type="submit"
                            class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200"
                        >
                            icon(data: oxidt_icons::HIDE)
                            (t(cx, "Hide column"))
                        </button>
                    </form>
                </div>
            </header>
            for &index in &column.rows {
                let row = &rows[index];
                board_card(
                    id: id,
                    base: base,
                    row: row,
                    from: column.group.as_deref(),
                    targets: targets,
                    group: group,
                    shown: shown,
                    people: people,
                    related_pages: related_pages,
                    formats: formats,
                    row_href: row_href
                )
            }
            <form
                method="post"
                action=(&new_action)
                data-json=""
                data-new-row=(row_href)
            >
                if !value.is_empty() {
                    <input type="hidden" name=(field_name(group)) value=(&value)>
                }
                <button
                    type="submit"
                    class="flex h-8 w-full cursor-pointer items-center gap-2 rounded-field px-2 text-sm text-base-content/50 hover:bg-base-200 hover:text-base-content"
                >
                    icon(data: oxidt_icons::ADD)
                    (t(cx, "New"))
                </button>
            </form>
        </section>
    }
    .boxed())
}

/// A card: the title and the shown properties; a click opens the row. Its "…" (on hover or
/// focus) moves it to any other group, hidden and empty ones included (`Board::targets`).
#[component]
async fn board_card(
    cx: &Cx,
    id: &str,
    base: &str,
    row: &DatabaseRow,
    from: Option<&str>,
    targets: &[(Option<String>, String)],
    group: &Property,
    shown: &[&Property],
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    row_href: &str,
    formats: &NumberFormats,
) -> Result<impl View> {
    let menu = format!("{id}-card-{}-{}", row.id, from.unwrap_or("none"));
    let action = format!("{base}/rows/{}/cells/{}", row.id, group.id);
    let name = field_name(group);
    let stored = row.values.get(&group.id.to_string());
    // Every other group, hidden and empty ones included, with the values the cell takes there.
    let targets: Vec<(String, &str, Vec<String>)> = targets
        .iter()
        .filter(|(to, _)| to.as_deref() != from)
        .map(|(to, name)| {
            let to = to.as_deref();
            (
                to.unwrap_or_default().to_owned(),
                name.as_str(),
                moved(&group.kind, stored, from, to),
            )
        })
        .collect();
    let values: Vec<(&str, CellDisplay)> = shown
        .iter()
        .map(|property| {
            (
                property.name.as_str(),
                cell_display_in(
                    property,
                    row,
                    people,
                    related_pages,
                    formats,
                    &time_zone(cx),
                ),
            )
        })
        .filter(|(_, display)| *display != CellDisplay::Empty)
        .collect();
    let title = if row.title.is_empty() {
        t(cx, "Untitled")
    } else {
        row.title.clone()
    };
    Ok(view! {
        <article
            data-card=(row.id.to_string())
            draggable="true"
            class="group/card relative rounded-field border [overflow-wrap:anywhere] border-base-300 bg-base-100 shadow-xs hover:bg-base-200/60"
        >
            <a
                href=(format!("{row_href}{}", row.id))
                class="grid gap-1.5 px-2.5 py-2 text-sm"
            >
                <span
                    class=(if row.title.is_empty() {
                        "font-medium text-base-content/40"
                    } else {
                        "font-medium"
                    })
                >
                    (&title)
                </span>
                for (label, display) in &values {
                    <span
                        class="flex min-w-0 items-center gap-1 text-xs"
                        title=(*label)
                    >
                        db_cell(display: display, plain: true)
                    </span>
                }
            </a>
            <button
                type="button"
                popovertarget=(&menu)
                style=(format!("anchor-name: --{menu}"))
                aria-label=(t(cx, "Move {title}").replace("{title}", &title))
                title=(t(cx, "Move to"))
                class="btn btn-ghost btn-xs btn-square [@media(pointer:coarse)]:size-10 absolute end-1 top-1 font-normal text-base-content/60 opacity-0 group-hover/card:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
            >
                icon(data: oxidt_icons::MORE)
            </button>
            <div
                id=(&menu)
                popover="auto"
                style=(format!("position-anchor: --{menu}"))
                class="popover w-48 text-sm"
            >
                <p class="px-1.5 pb-1 text-xs text-base-content/60">
                    (t(cx, "Move to"))
                </p>
                for (to, label, fields) in &targets {
                    <form method="post" action=(&action) data-cell="" data-move-to=(to)>
                        for value in fields {
                            <input type="hidden" name=(&name) value=(value)>
                        }
                        <button
                            type="submit"
                            class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200"
                        >
                            (*label)
                        </button>
                    </form>
                }
            </div>
        </article>
    }
    .boxed())
}
