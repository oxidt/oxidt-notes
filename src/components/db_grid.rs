use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    CellDisplay, DatabaseRow, DatabaseView, Id, Member, NumberFormats, Property, PropertyKind,
    PropertyType, RelatedPage, UnreadableProperty, ViewColumn, cell_display_in, filter_operators,
    number_config, raw_text,
    relations::{self, Lost},
    sortable, value_tag, view_properties,
};
use serde_json::Value;
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::db_add_property::{RollupSource, db_add_property};
use super::db_cell::{NOT_VALID, db_cell, display_text, tag_class};
use super::db_field::{db_field, field_name, has_field};
use super::db_menu::db_menu;
use super::db_property_edit::{EditContext, db_property_edit, delete_confirm};
use super::db_toolbar::filter_form;
use super::notes_text::{t, t_core, time_zone};

/// For a caller that passes no rollup number formats.
static NO_FORMATS: std::sync::LazyLock<NumberFormats> =
    std::sync::LazyLock::new(NumberFormats::new);
use super::db_types::{type_icon, type_label};

/// A database as an editable grid, laid out like a Notion table: a header row with each
/// type's icon, a "+" header that adds a property, one line per row, and a quiet "New row"
/// line at the end. Every change is a form POST; menus and cell editors are
/// native popovers, so the grid works without script.
///
/// Pass rows that are already filtered, sorted and computed, as for `db_table`. `id` prefixes
/// the element ids and must be unique on the page. The forms post to routes under `base`:
///
/// - `{base}/properties`: add a property (see `db_add_property`);
/// - `{base}/formula`: a formula's result type or error while it is typed (see
///   `db_add_property`);
/// - `{base}/properties/{property}`: rename it (`name`), or delete it (`action=delete`);
/// - `{base}/rows`: add an empty row (`data-new-row`: `db_script` puts the cursor in its title);
/// - `{base}/views/{view}/filter/clear`: remove the view's filter rules, offered when nothing
///   matches them;
/// - `{base}/views/{view}/width`: set one column's width in this view (`property`, `width` in
///   pixels; keep it within the widths a column can have, as `ViewColumn::new` does). Only
///   `db_script` posts it;
/// - `{base}/rows/{row}/cells/{property}`: set one cell from the fields named
///   `db_field::field_name(property)`. Pass them to `value_from_form`, then `parse_value`; for
///   the title property the one field is the row's title. An unticked checkbox sends no field.
///
/// A cell's editor opens over the cell. For a script that saves without reloading, each row
/// is a `<tr id="{id}-r-{row}">`, each cell form has `data-cell` (and `data-refresh="view"`
/// for a relation, whose save can change other rows), and each holds an empty
/// `[data-cell-error]` paragraph for the reason a value was refused. Without script, text-like
/// editors show a Save button until the script has started (`[data-js]` on the root element).
///
/// `row_href`, completed with the row id, opens a row from an "Open" link in its title cell,
/// shown on row hover or focus. The grid scrolls sideways inside its own box, its first
/// column pinned (at most 40% of the width on phones).
///
/// With `db_script`, the header row stays at the top of the window while the page scrolls
/// past the table, and the arrow keys move between cells. The right edge of each header
/// resizes its column: dragged, or with Left and Right when it has focus (`[data-resize]`, a
/// `role="separator"`). The pinned column's width is fixed on phones, so its edge is not there.
///
/// Relations and rollups: `databases` and `sources` feed the add-property menu (see
/// `db_add_property`). A relation cell shows its linked rows as chips, each opening
/// `related_href` with `{database}` and `{row}` filled in; with the target's rows in
/// `link_options` (by database id) a click opens a picker over the cell that saves on each
/// tick, through the same cell route (one field per linked row id). Rollups are read-only.
/// `number_formats` gives rollups the format of the numbers they read (`16 h`).
///
/// With `edit`, each header menu has "Edit property", opening `db_property_edit` in place of
/// the menu, and its delete confirmation names what goes ("Delete Due and its values in 8
/// rows?").
///
/// ```ignore
/// view! {
///     db_grid(
///         id: "tasks",
///         base: "/db/tasks",
///         properties: &properties,
///         view: &view,
///         rows: &rows,
///         people: &people,
///         related_pages: &related_pages,
///         row_href: Some("/db/tasks?row=")
///     )
/// }
/// ```
#[component]
pub async fn db_grid(
    cx: &Cx,
    id: &str,
    base: &str,
    properties: &[Property],
    view: &DatabaseView,
    rows: &[DatabaseRow],
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    #[default] row_href: Option<&str>,
    #[default] databases: &[(Id, String)],
    #[default] sources: &[RollupSource],
    #[default] link_options: Option<&HashMap<Id, Vec<(Id, String)>>>,
    #[default] related_href: Option<&str>,
    #[default] number_formats: Option<&NumberFormats>,
    #[default] edit: Option<&EditContext>,
    #[default] search: bool,
) -> Result<impl View> {
    let formats = number_formats.unwrap_or(&NO_FORMATS);
    let columns: Vec<(&Property, u16)> = view_properties(properties, view)
        .into_iter()
        .map(|property| (property, column_width(view, property)))
        .collect();
    // The widths a column can have, as core keeps them.
    let bound = |width| ViewColumn::new(Id::nil(), false, Some(width), false).width;
    let (min_width, max_width) = (bound(0).to_string(), bound(u64::MAX).to_string());
    // The edge that resizes a column sits on its grid line; nothing shows until it is hovered,
    // dragged or focused, and only once the script runs. It stays inside its own header: the
    // next one is painted over it.
    let resize = "absolute inset-y-0 -end-px z-[1] hidden w-2 cursor-col-resize touch-none select-none outline-none! after:absolute after:inset-y-0 after:end-0 after:w-0.5 hover:after:bg-primary focus-visible:after:bg-primary data-[resizing]:after:bg-primary [[data-js]_&]:block";
    let unreadable = edit.map_or(&[][..], |edit| edit.unreadable.as_slice());
    let span = (columns.len() + unreadable.len() + 2).to_string();
    let add_id = format!("{id}-add");
    let view_action = format!("{base}/views/{}", view.id);
    let width_action = format!("{view_action}/width");
    let add_action = format!("{base}/properties");
    let formula_preview = format!("{base}/formula");
    let new_action = format!("{base}/rows");
    // An empty view with filter rules says so, and offers to clear them.
    let filtered = !view.config.filter.children.is_empty();
    let clear_action = format!("{view_action}/filter/clear");
    // The first column (the title, normally) stays in sight when the table scrolls sideways;
    // on phones it takes at most 40% of the width, so the other columns have room. The
    // scroll padding keeps a cell reached by Tab from landing under it.
    let pinned = columns.first().map(|(property, _)| property.id);
    let pinned_width = columns.first().map_or(0, |(_, width)| *width);
    Ok(view! {
        // `db_script` moves the header row down by `--head`, the part of the table above the
        // window: the box scrolls sideways, so sticky cells follow it and not the page.
        <div
            data-grid=""
            style=(format!("--pinned: {pinned_width}px"))
            class="overflow-x-auto overscroll-x-contain scroll-ps-(--pinned) max-sm:scroll-ps-[40vw]"
        >
            // Separate borders: a collapsed border stays behind when its sticky cell moves.
            <table
                class="w-max min-w-full border-separate border-spacing-0 text-sm tabular-nums [&_td_:is(a,button,[tabindex])]:scroll-mt-10"
            >
                <thead>
                    <tr>
                        for (property, width) in &columns {
                            <th
                                scope="col"
                                style=(format!("width: {width}px; min-width: {width}px"))
                                class=(if pinned == Some(property.id) {
                                    "sticky start-0 top-(--head,0px) z-[3] border-b border-e border-base-300 bg-base-100 p-0 text-start font-normal text-base-content/60 max-sm:w-[40vw]! max-sm:min-w-[40vw]! max-sm:max-w-[40vw]!"
                                } else {
                                    "sticky top-(--head,0px) z-[2] border-b border-e border-base-300 bg-base-100 p-0 text-start font-normal text-base-content/60"
                                })
                            >
                                column_header(
                                    id: id,
                                    base: base,
                                    view_action: &view_action,
                                    property: property,
                                    note: edit
                                        .and_then(
                                            |edit| edit
                                                    .broken
                                                    .get(&property.id)
                                                    .map(|note| t_core(cx, note)),
                                        )
                                        .or_else(
                                            || {
                                                lost_note(property, properties, sources, link_options).map(
                                                    |lost| t(cx, lost),
                                                )
                                            },
                                        ),
                                    formats: formats,
                                    edit: edit
                                )
                                <div
                                    role="separator"
                                    aria-orientation="vertical"
                                    aria-label=(t(cx, "Resize {name}").replace(
                                        "{name}",
                                        &property.name,
                                    ))
                                    aria-valuenow=(width.to_string())
                                    aria-valuemin=(&min_width)
                                    aria-valuemax=(&max_width)
                                    tabindex="0"
                                    data-resize=(&width_action)
                                    data-property=(property.id.to_string())
                                    class=(if pinned == Some(property.id) {
                                        format!("{resize} max-sm:hidden!")
                                    } else {
                                        resize.to_owned()
                                    })
                                ></div>
                            </th>
                        }
                        for property in unreadable {
                            <th
                                scope="col"
                                style="width: 200px; min-width: 200px"
                                class="sticky top-(--head,0px) z-[2] border-b border-e border-base-300 bg-base-100 p-0 text-start font-normal text-base-content/60"
                            >
                                unreadable_header(id: id, base: base, property: property)
                            </th>
                        }
                        <th
                            class="sticky top-(--head,0px) z-[2] w-9 min-w-9 border-b border-base-300 bg-base-100 p-0 text-start font-normal"
                        >
                            db_add_property(
                                id: &add_id,
                                action: &add_action,
                                databases: databases,
                                sources: sources,
                                formula_preview: Some(&formula_preview),
                                references: edit.map_or(
                                    &[][..],
                                    |edit| edit.references.as_slice(),
                                )
                            )
                        </th>
                        <th
                            class="sticky top-(--head,0px) z-[2] w-full border-b border-base-300 bg-base-100 p-0"
                        ></th>
                    </tr>
                </thead>
                <tbody>
                    for row in rows {
                        <tr id=(format!("{id}-r-{}", row.id)) class="group/row">
                            for (property, _) in &columns {
                                <td
                                    class=(if pinned == Some(property.id) {
                                        "sticky start-0 z-[1] border-e border-b border-base-300 bg-base-100 p-0 align-top"
                                    } else {
                                        "relative border-e border-b border-base-300 p-0 align-top"
                                    })
                                >
                                    grid_cell(
                                        id: id,
                                        base: base,
                                        property: property,
                                        row: row,
                                        display: cell_display_in(
                                            property,
                                            row,
                                            people,
                                            related_pages,
                                            formats,
                                            &time_zone(cx),
                                        ),
                                        row_href: row_href,
                                        related_pages: related_pages,
                                        link_options: link_options,
                                        related_href: related_href,
                                        search: search
                                    )
                                </td>
                            }
                            // Read-only: the value as stored, for reading.
                            for property in unreadable {
                                <td
                                    tabindex="-1"
                                    class="min-h-9 scroll-mt-10 border-e border-b border-base-300 px-2 py-2 align-top text-base-content/50 [overflow-wrap:anywhere]"
                                >
                                    if let Some(raw) = row.values.get(&property.id.to_string()) {
                                        (raw_text(raw))
                                    }
                                </td>
                            }
                            <td colspan="2" class="border-b border-base-300 p-0"></td>
                        </tr>
                    }
                    if rows.is_empty() {
                        <tr>
                            <td
                                colspan=(span.as_str())
                                class="border-b border-base-300 px-2 py-2 text-base-content/60"
                            >
                                if filtered {
                                    <form
                                        method="post"
                                        action=(&clear_action)
                                        class="sticky start-2 max-w-[calc(100vw-3rem)] flex flex-col items-center gap-2 py-4 text-center"
                                    >
                                        (t(cx, "No rows match this view's filter."))
                                        <button type="submit" class="btn btn-sm max-sm:btn-md">
                                            (t(cx, "Clear the filter"))
                                        </button>
                                    </form>
                                } else {
                                    <p
                                        class="sticky start-2 max-w-[calc(100vw-3rem)] py-4 text-center"
                                    >
                                        (t(cx, "No rows yet."))
                                    </p>
                                }
                            </td>
                        </tr>
                    }
                    <tr>
                        <td
                            colspan=(span.as_str())
                            class="border-b border-base-300 p-0"
                        >
                            <form
                                method="post"
                                action=(&new_action)
                                data-json=""
                                data-new-row=(row_href.unwrap_or_default())
                            >
                                <button
                                    type="submit"
                                    class="flex h-9 w-full cursor-pointer items-center gap-2 px-2 text-base-content/50 hover:bg-base-200 hover:text-base-content"
                                >
                                    // In sight however far the table is scrolled.
                                    <span class="sticky start-2 flex items-center gap-2">
                                        icon(data: oxidt_icons::ADD)
                                        (t(cx, "New row"))
                                    </span>
                                </button>
                            </form>
                        </td>
                    </tr>
                </tbody>
            </table>
        </div>
    }
    .boxed())
}

/// A column's header: its type icon and name, opening its menu: the name (renamed on Enter,
/// or as you type with a script), its type, then sort, filter by it, hide it in this view, and
/// delete it. Filter opens in place of the menu, with a way back.
#[component]
async fn column_header(
    cx: &Cx,
    id: &str,
    base: &str,
    view_action: &str,
    property: &Property,
    note: Option<String>,
    formats: &NumberFormats,
    edit: Option<&EditContext>,
) -> Result<impl View> {
    let menu = format!("{id}-h-{}", property.id);
    let label = format!("{menu}-label");
    let property_type = property.kind.property_type();
    let action = format!("{base}/properties/{}", property.id);
    let sort_action = format!("{view_action}/sort");
    let filter_action = format!("{view_action}/filter");
    let property_id = property.id.to_string();
    let is_title = property.kind == PropertyKind::Title;
    let can_sort = sortable(&property.kind);
    let can_filter = !filter_operators(property.kind.filter_type()).is_empty();
    let item = "flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200";
    let rest = "grid group-has-[details[data-pane][open]]/menu:hidden";
    let (question, notes) = match edit {
        Some(edit) => (
            edit.delete_question(&|text| t(cx, text), property),
            edit.delete_notes(&|text| t(cx, text), property),
        ),
        None => (
            t(cx, "Delete {name} and its value in every row?").replace("{name}", &property.name),
            Vec::new(),
        ),
    };
    Ok(view! {
        <button
            type="button"
            popovertarget=(&menu)
            style=(format!("anchor-name: --{menu}"))
            class="flex h-9 w-full cursor-pointer items-center gap-1.5 px-2 hover:text-base-content"
        >
            <span class="shrink-0">icon(data: type_icon(property_type))</span>
            <span id=(&label) class="truncate">(&property.name)</span>
            // Broken by a deleted dependency: the reason is in the menu.
            if let Some(note) = &note {
                <span title=(note) class="shrink-0 text-warning">
                    icon(data: oxidt_icons::WARNING, label: note.as_str())
                </span>
            }
        </button>
        db_menu(
            id: &menu,
            label: property.name.clone(),
            class: "group/menu w-72",
            <div class=(rest)>
                // Enter renames; a script also saves as you type and on leaving the field.
                <form
                    method="post"
                    action=(&action)
                    data-autosave=""
                    data-label=(&label)
                    class="grid gap-1 p-1"
                >
                    <input
                        type="text"
                        name="name"
                        value=(&property.name)
                        required=(true)
                        maxlength="200"
                        aria-label=(t(cx, "Property name"))
                        autofocus=(true)
                        class="input input-sm w-full"
                    >
                    <p
                        class="flex items-center gap-1.5 px-1 text-xs text-base-content/55"
                    >
                        icon(data: type_icon(property_type))
                        (t(cx, type_label(property_type)))
                    </p>
                    if let Some(note) = &note {
                        <p class="px-1 text-xs text-base-content/55">(note)</p>
                    }
                    <button
                        type="submit"
                        class="btn btn-sm w-full [[data-js]_&]:hidden"
                    >
                        (t(cx, "Rename"))
                    </button>
                </form>
                <div class="my-1 border-t border-base-300"></div>
                if can_sort {
                    <form method="post" action=(&sort_action)>
                        <input type="hidden" name="property" value=(&property_id)>
                        <button type="submit" name="direction" value="asc" class=(item)>
                            icon(data: oxidt_icons::SORT)
                            (t(cx, "Sort ascending"))
                        </button>
                        <button
                            type="submit"
                            name="direction"
                            value="desc"
                            class=(item)
                        >
                            icon(data: oxidt_icons::SORT)
                            (t(cx, "Sort descending"))
                        </button>
                    </form>
                }
            </div>
            if can_filter {
                <details
                    data-pane="filter"
                    class="group/pane group-has-[details[data-pane][open]]/menu:not-open:hidden"
                >
                    <summary
                        class="flex w-full cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200 group-open/pane:text-base-content/60 [&::-webkit-details-marker]:hidden"
                    >
                        <span class="group-open/pane:hidden">
                            icon(data: oxidt_icons::FILTER)
                        </span>
                        <span class="hidden group-open/pane:inline">
                            icon(data: oxidt_icons::LEFT, label: t(cx, "Back"))
                        </span>
                        (t(cx, "Filter by this property"))
                    </summary>
                    filter_form(
                        action: &filter_action,
                        property: property,
                        number: number_config(property, formats)
                    )
                </details>
            }
            if let Some(edit) = edit {
                <details
                    data-pane="edit"
                    class="group/pane group-has-[details[data-pane][open]]/menu:not-open:hidden"
                >
                    <summary
                        class="flex w-full cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200 group-open/pane:text-base-content/60 [&::-webkit-details-marker]:hidden"
                    >
                        <span class="group-open/pane:hidden">
                            icon(data: oxidt_icons::EDIT)
                        </span>
                        <span class="hidden group-open/pane:inline">
                            icon(data: oxidt_icons::LEFT, label: t(cx, "Back"))
                        </span>
                        (t(cx, "Edit property"))
                    </summary>
                    db_property_edit(id: &menu, property: property, edit: edit)
                </details>
            }
            <div class=(rest)>
                if !is_title {
                    <form method="post" action=(view_action)>
                        <input type="hidden" name="action" value="hide">
                        <input type="hidden" name="property" value=(&property_id)>
                        <button type="submit" class=(item)>
                            icon(data: oxidt_icons::HIDE)
                            (t(cx, "Hide in this view"))
                        </button>
                    </form>
                    <div class="my-1 border-t border-base-300"></div>
                    <details>
                        <summary
                            class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 text-error hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                        >
                            icon(data: oxidt_icons::TRASH)
                            (t(cx, "Delete property"))
                        </summary>
                        delete_confirm(
                            action: action.clone(),
                            question: question,
                            notes: notes
                        )
                    </details>
                }
            </div>
        )
    }
    .boxed())
}

/// The header of a property whose stored type or settings cannot be read: its name with the
/// warning marker, opening a menu with the reason and "Delete property".
#[component]
async fn unreadable_header(
    cx: &Cx,
    id: &str,
    base: &str,
    property: &UnreadableProperty,
) -> Result<impl View> {
    let menu = format!("{id}-h-{}", property.id);
    Ok(view! {
        <button
            type="button"
            popovertarget=(&menu)
            style=(format!("anchor-name: --{menu}"))
            class="flex h-9 w-full cursor-pointer items-center gap-1.5 px-2 hover:text-base-content"
        >
            <span class="truncate">(&property.name)</span>
            <span title=(t_core(cx, &property.reason)) class="shrink-0 text-warning">
                icon(data: oxidt_icons::WARNING, label: t_core(cx, &property.reason))
            </span>
        </button>
        db_menu(
            id: &menu,
            label: property.name.clone(),
            class: "w-72",
            <p class="px-2 pt-1 pb-2 text-xs text-base-content/60">
                (t(
                    cx,
                    "This property cannot be read. {reason} Its values are kept, read-only.",
                ).replace("{reason}", &t_core(cx, &property.reason)))
            </p>
            <div class="my-1 border-t border-base-300"></div>
            <details>
                <summary
                    class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 text-error hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                >
                    icon(data: oxidt_icons::TRASH)
                    (t(cx, "Delete property"))
                </summary>
                delete_confirm(
                    action: format!("{base}/properties/{}", property.id),
                    question: t(cx, "Delete {name} and its value in every row?").replace(
                        "{name}",
                        &property.name,
                    ),
                    notes: Vec::new()
                )
            </details>
        )
    }
    .boxed())
}

/// A column's width in this view: the view's own, else the property's.
fn column_width(view: &DatabaseView, property: &Property) -> u16 {
    view.config
        .columns
        .iter()
        .find(|column| column.property_id == property.id)
        .map_or_else(|| property.column().width, |column| column.width)
}

/// Numbers, number formulas and rollups that give a number align to the end.
pub fn is_numeric(kind: &PropertyKind) -> bool {
    kind.filter_type() == PropertyType::Number
}

/// Why a relation or rollup column shows nothing, for its header menu: what it lost.
fn lost_note(
    property: &Property,
    properties: &[Property],
    sources: &[RollupSource],
    link_options: Option<&HashMap<Id, Vec<(Id, String)>>>,
) -> Option<&'static str> {
    // Without the targets' rows the grid cannot tell what is gone.
    let alive = link_options?;
    let targets = |database: Id| {
        alive.contains_key(&database).then(|| {
            sources
                .iter()
                .find(|(relation, _)| {
                    matches!(&relation.kind, PropertyKind::Relation(c) if c.database_id == database)
                })
                .map(|(_, targets)| targets.clone())
                .unwrap_or_default()
        })
    };
    Some(lost_text(relations::lost(property, properties, targets)?))
}

// Labels: English keys, translated where they are shown (`notes_text::t`).
/// Why a relation or rollup shows nothing, for people.
pub fn lost_text(lost: Lost) -> &'static str {
    match lost {
        Lost::Database => "The linked database was deleted.",
        Lost::Relation => "Its relation was deleted.",
        Lost::Property => "The property it reads was deleted.",
    }
}

enum Mode {
    /// A checkbox: one click ticks or unticks it.
    Toggle,
    /// A formula or another computed value.
    ReadOnly,
    /// A click opens the editor.
    Edit,
}

/// One cell: its value, and a click (or Enter) opens the editor that fits its type over it.
/// Checkboxes toggle in one click; computed cells are read-only. The grid's cells, and with
/// `page` a row opened as a page: a property's value as its cell shows it, left-aligned, with
/// a quiet "Empty", edited in place with the same save, refusal and conflict behaviour. Its
/// forms post to `{base}/rows/{row}/cells/{property}` as in `db_grid`.
/// What a relation or reference cell holds now, as `(id, title)` choices, in order.
pub fn current_choices(
    property: &Property,
    row: &DatabaseRow,
    related_pages: &BTreeMap<String, RelatedPage>,
) -> Vec<(Id, String)> {
    row.values
        .get(&property.id.to_string())
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|id| {
            let page = related_pages.get(id)?;
            Some((id.parse().ok()?, oxidt_notes_core::references::label(page)))
        })
        .collect()
}

#[component]
pub async fn grid_cell(
    cx: &Cx,
    id: &str,
    base: &str,
    property: &Property,
    row: &DatabaseRow,
    display: CellDisplay,
    row_href: Option<&str>,
    related_pages: &BTreeMap<String, RelatedPage>,
    link_options: Option<&HashMap<Id, Vec<(Id, String)>>>,
    related_href: Option<&str>,
    #[default] page: bool,
    #[default] search: bool,
) -> Result<impl View> {
    // With `search`, a relation's or reference's picker asks the app for its choices as you
    // type (`{base}/properties/{property}/options?q=`).
    let search_href = search.then(|| format!("{base}/properties/{}/options", property.id));
    let editor = format!("{id}-c-{}-{}", row.id, property.id);
    let empty = page && display == CellDisplay::Empty;
    // A relation edits its links when its target's rows are known; chips open linked rows.
    let first_page: Option<&[(Id, String)]> = match &property.kind {
        PropertyKind::Relation(config) => link_options
            .and_then(|options| options.get(&config.database_id))
            .map(Vec::as_slice),
        // A reference's choices are the app's, under the property's own id.
        PropertyKind::Reference(_) => link_options
            .and_then(|options| options.get(&property.id))
            .map(Vec::as_slice),
        _ => None,
    };
    let is_relation = matches!(
        property.kind,
        PropertyKind::Relation(_) | PropertyKind::Reference(_)
    );
    // The app passes a first page of choices; what the cell holds now is always among them,
    // first, so it can be unticked.
    let options: Option<Vec<(Id, String)>> = first_page.map(|first| {
        current_choices(property, row, related_pages)
            .into_iter()
            .chain(first.iter().cloned())
            .fold(Vec::new(), |mut all, (id, title)| {
                if !all.iter().any(|(seen, _)| *seen == id) {
                    all.push((id, title));
                }
                all
            })
    });
    let chips: Vec<(Option<String>, String)> = if is_relation {
        row.values
            .get(&property.id.to_string())
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|id| related_pages.get(id).map(|page| (id, page)))
            .map(|(id, page)| {
                // A reference's target opens where the app says; a row through the template.
                let href = page.href.clone().or_else(|| {
                    related_href.map(|template| {
                        template
                            .replace("{database}", &page.database_id.to_string())
                            .replace("{row}", id)
                    })
                });
                let title = if page.title.is_empty() {
                    t(cx, "Untitled")
                } else {
                    oxidt_notes_core::references::label(page)
                };
                (href, title)
            })
            .collect()
    } else {
        Vec::new()
    };
    // Every trigger is named by its property and what it shows: "Hours: 16 h", "Due: empty".
    let edit_label = match (&display, is_relation) {
        (_, true) if chips.is_empty() => t(cx, "{name}: empty").replace("{name}", &property.name),
        (_, true) => format!(
            "{}: {}",
            property.name,
            chips
                .iter()
                .map(|(_, title)| title.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        (CellDisplay::Empty, _) if property.kind == PropertyKind::Title => {
            t(cx, "{name}: Untitled").replace("{name}", &property.name)
        }
        (display, _) => format!("{}: {}", property.name, display_text(cx, display)),
    };
    let action = format!("{base}/rows/{}/cells/{}", row.id, property.id);
    let name = field_name(property);
    let value = row.values.get(&property.id.to_string());
    // A date range's start, for "Remove the end date".
    let range_start = value
        .filter(|value| value.get("end").is_some_and(|end| !end.is_null()))
        .and_then(|value| value.get("start"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let ticked = display == CellDisplay::Checkbox(true);
    // A stored value that does not fit: its raw text, shown over a select's options (other
    // editors show it through `db_field`).
    let invalid = match &display {
        CellDisplay::Invalid(raw) => Some(format!("{}: {raw}", t(cx, NOT_VALID))),
        _ => None,
    };
    let is_title = property.kind == PropertyKind::Title;
    // The tag of what this editor shows: a save is refused if the value changed underneath
    // (relations merge their links instead, so they send none).
    let base = if is_title {
        value_tag(Some(&Value::String(row.title.clone())))
    } else {
        value_tag(value)
    };
    let numeric = !page && is_numeric(&property.kind);
    let mode = match &property.kind {
        PropertyKind::Checkbox => Mode::Toggle,
        PropertyKind::Relation(_) | PropertyKind::Reference(_) if options.is_some() => Mode::Edit,
        kind if !is_title && !has_field(kind) => Mode::ReadOnly,
        _ => Mode::Edit,
    };
    // The title shows "Untitled" when empty; a link shows its label, as a link can not sit
    // inside the button that opens the editor.
    let (text, text_class) = match &display {
        // A long word breaks instead of widening the column.
        CellDisplay::Text(text) if is_title => {
            (Some(text.clone()), "font-medium [overflow-wrap:anywhere]")
        }
        CellDisplay::Empty if is_title => {
            (Some(t(cx, "Untitled")), "font-medium text-base-content/40")
        }
        CellDisplay::Link { label, .. } => (
            Some(label.clone()),
            "underline decoration-base-content/30 underline-offset-2 [overflow-wrap:anywhere]",
        ),
        _ => (None, ""),
    };
    let link = match &display {
        CellDisplay::Link { href, .. } => Some(href.clone()),
        _ => None,
    };
    let (trigger_class, read_class) = if numeric {
        (
            "flex min-h-9 w-full cursor-pointer items-start justify-end px-2 py-2 text-end hover:bg-base-200/60",
            "min-h-9 px-2 py-2 text-end",
        )
    } else {
        (
            "flex min-h-9 w-full cursor-pointer items-start px-2 py-2 text-start hover:bg-base-200/60",
            "min-h-9 px-2 py-2",
        )
    };
    let open = row_href
        .filter(|_| is_title)
        .map(|href| format!("{href}{}", row.id));
    // On touch screens "Open row" is always shown: the title leaves room for it.
    let trigger_class = if open.is_some() {
        format!("{trigger_class} [@media(hover:none)]:pe-9")
    } else {
        trigger_class.to_owned()
    };
    let toggle_label = format!(
        "{}: {}",
        property.name,
        if ticked {
            t(cx, "ticked")
        } else if invalid.is_some() {
            t(cx, "not valid")
        } else {
            t(cx, "not ticked")
        }
    );
    // Text-like editors save on Enter or on leaving the cell; picks save at once.
    let picks = matches!(
        property.kind,
        PropertyKind::Select(_)
            | PropertyKind::Status(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Relation(_)
            | PropertyKind::Reference(_)
    );
    // Without script only option buttons submit by themselves.
    let needs_save = !matches!(
        property.kind,
        PropertyKind::Select(_) | PropertyKind::Status(_)
    );
    Ok(view! {
        // Shown on row hover or focus; always on touch screens.
        if let Some(href) = &open {
            <a
                href=(href)
                class="absolute end-1 top-1.5 z-[1] flex items-center gap-1 rounded-field border border-base-300 bg-base-100 px-1.5 py-0.5 text-xs text-base-content/70 opacity-0 shadow-sm hover:text-base-content focus-visible:opacity-100 group-hover/row:opacity-100 group-focus-within/row:opacity-100 [@media(hover:none)]:opacity-100"
            >
                icon(data: oxidt_icons::EXPAND)
                // The icon alone on phones, where the pinned column is narrow, and on touch
                // screens, where it is always shown.
                <span class="max-sm:sr-only [@media(hover:none)]:sr-only">
                    (t(cx, "Open row"))
                </span>
            </a>
        }
        match mode {
            Mode::Toggle => {
                <form
                    method="post"
                    action=(&action)
                    data-cell=""
                    class="flex min-h-9 items-center px-2"
                >
                    <input type="hidden" name="base" value=(&base)>
                    if !ticked {
                        <input type="hidden" name=(&name) value="on">
                    }
                    <button
                        type="submit"
                        aria-label=(&toggle_label)
                        aria-pressed=(if ticked { "true" } else { "false" })
                        class="cursor-pointer rounded-selector text-base"
                    >
                        if ticked {
                            icon(data: oxidt_icons::CHECKED)
                        } else if let Some(invalid) = &invalid {
                            <span title=(invalid) class="text-warning">
                                icon(data: oxidt_icons::WARNING)
                            </span>
                        } else {
                            <span class="text-base-content/35">
                                icon(data: oxidt_icons::UNCHECKED)
                            </span>
                        }
                    </button>
                </form>
            }
            Mode::ReadOnly => {
                // The arrow keys stop here too; Tab passes it by.
                <div class=(read_class) tabindex=((!page).then_some("-1"))>
                    if empty {
                        <span class="text-base-content/35">(t(cx, "Empty"))</span>
                    } else {
                        db_cell(display: &display)
                    }
                </div>
            }
            Mode::Edit => {
                if is_relation {
                    // The cell opens the picker; each chip, on top, opens its row.
                    <div class="relative min-h-9">
                        <button
                            type="button"
                            popovertarget=(&editor)
                            style=(format!("anchor-name: --{editor}"))
                            aria-label=(&edit_label)
                            class="absolute inset-0 cursor-pointer hover:bg-base-200/60"
                        ></button>
                        <span
                            class="pointer-events-none relative flex flex-wrap gap-1 px-2 py-2"
                        >
                            if page && chips.is_empty() {
                                <span class="text-base-content/35">(t(cx, "Empty"))</span>
                            }
                            for (href, title) in &chips {
                                if let Some(href) = href {
                                    <a
                                        href=(href)
                                        class="badge badge-sm pointer-events-auto max-w-full truncate underline-offset-2 hover:underline"
                                    >
                                        (title)
                                    </a>
                                } else {
                                    <span class="badge badge-sm max-w-full truncate">
                                        (title)
                                    </span>
                                }
                            }
                        </span>
                    </div>
                } else {
                    <button
                        type="button"
                        popovertarget=(&editor)
                        style=(format!("anchor-name: --{editor}"))
                        aria-label=(&edit_label)
                        class=(&trigger_class)
                    >
                        if let Some(text) = &text {
                            <span class=(text_class)>(text)</span>
                        } else if empty {
                            <span class="text-base-content/35">(t(cx, "Empty"))</span>
                        } else {
                            db_cell(display: &display)
                        }
                    </button>
                }
                <div
                    id=(&editor)
                    popover="auto"
                    style=(format!("position-anchor: --{editor}"))
                    class=(if page {
                        // On a page the value column is wide: the editor is as wide as it needs.
                        "popover m-0 w-max min-w-64 max-w-[min(28rem,calc(100vw-2rem))] overflow-x-hidden rounded-field border-0 p-0 text-sm font-normal outline-2 outline-primary [position-area:none] top-[anchor(top)] left-[anchor(left)]"
                    } else if !matches!(
                        property.kind,
                        PropertyKind::Title
                            | PropertyKind::Text
                            | PropertyKind::Number(_)
                            | PropertyKind::Url
                            | PropertyKind::Email
                            | PropertyKind::Phone,
                    ) {
                        // At least the cell's height: a wrapped value does not show below it.
                        // Choices and dates need room; the frame is drawn inside the cell's edges.
                        "popover m-0 min-h-[anchor-size(height)] w-max min-w-[max(anchor-size(width),16rem)] max-w-[min(28rem,calc(100vw-2rem))] overflow-x-hidden rounded-none border-0 p-0 text-sm font-normal outline-2 -outline-offset-2 outline-primary [position-area:none] top-[anchor(top)] left-[anchor(left)]"
                    } else {
                        // Typed values are edited in the cell itself: its size, its square corners.
                        "popover m-0 min-h-[anchor-size(height)] w-[max(anchor-size(width),10rem)] overflow-x-hidden rounded-none border-0 p-0 text-sm font-normal outline-2 -outline-offset-2 outline-primary [position-area:none] top-[anchor(top)] left-[anchor(left)]"
                    })
                >
                    <form
                        method="post"
                        action=(&action)
                        data-cell=(if picks { "pick" } else { "text" })
                        data-refresh=(if is_relation { "view" } else { "row" })
                        class="grid [&>.input]:h-9 [&>.input]:w-full [&>.input]:border-0 [&>.input]:bg-transparent [&>.input]:px-2 [&>.input]:text-sm [&>.input]:shadow-none [&>.input]:outline-none! [&>.input_input]:outline-none! [&_.select]:m-1.5"
                    >
                        if matches!(
                                property.kind,
                                PropertyKind::Select(_) | PropertyKind::Status(_),
                            )
                            && let Some(invalid) = &invalid {
                            <p
                                class="px-2 pt-2 text-xs text-warning [overflow-wrap:anywhere]"
                            >
                                (invalid)
                            </p>
                        }
                        if !is_relation {
                            <input type="hidden" name="base" value=(&base)>
                        }
                        match &property.kind {
                            PropertyKind::Title => {
                                <input
                                    type="text"
                                    name=(&name)
                                    value=(&row.title)
                                    maxlength="500"
                                    placeholder=(t(cx, "Untitled"))
                                    aria-label=(&property.name)
                                    autofocus=(true)
                                    class="input input-sm w-full"
                                >
                            }
                            PropertyKind::Select(options) => {
                                option_list(
                                    name: &name,
                                    options: options
                                        .iter()
                                        .map(
                                            |o| (o.id.as_str(), o.name.as_str(), tag_class(o.color)),
                                        )
                                        .collect(),
                                    chosen: value.and_then(|v| v.as_str())
                                )
                            }
                            PropertyKind::Status(options) => {
                                option_list(
                                    name: &name,
                                    options: options
                                        .iter()
                                        .map(
                                            |o| (o.id.as_str(), o.name.as_str(), tag_class(o.color)),
                                        )
                                        .collect(),
                                    chosen: value.and_then(|v| v.as_str())
                                )
                            }
                            PropertyKind::MultiSelect(_) => {
                                <div class="p-2">
                                    db_field(property: property, value: value, autofocus: true)
                                </div>
                            }
                            PropertyKind::Date(_) => {
                                <div class="p-2">
                                    db_field(property: property, value: value, autofocus: true)
                                </div>
                            }
                            _ => {
                                db_field(
                                    property: property,
                                    value: value,
                                    autofocus: true,
                                    options: options.as_deref().unwrap_or_default(),
                                    search: search_href.as_deref()
                                )
                            }
                        }
                        <p
                            data-cell-error=""
                            class="hidden px-2 pb-2 text-xs text-error"
                        ></p>
                        if let Some(href) = &link {
                            <a
                                href=(href)
                                target="_blank"
                                rel="noopener noreferrer nofollow"
                                class="link px-2 pb-2 text-xs"
                            >
                                (t(cx, "Open the link"))
                            </a>
                        }
                        if needs_save {
                            <button
                                type="submit"
                                class="btn btn-primary btn-sm m-1.5 [[data-js]_&]:hidden"
                            >
                                (t(cx, "Save"))
                            </button>
                        }
                    </form>
                    // A range keeps its start when the end goes.
                    if let Some(start) = &range_start {
                        <form
                            method="post"
                            action=(&action)
                            data-cell=""
                            class="border-t border-base-300 p-1"
                        >
                            <input type="hidden" name=(&name) value=(start)>
                            <button
                                type="submit"
                                class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 text-base-content/60 hover:bg-base-200"
                            >
                                icon(data: oxidt_icons::CLOSE)
                                (t(cx, "Remove the end date"))
                            </button>
                        </form>
                    }
                </div>
            }
        }
    }
    .boxed())
}

/// A select's or status's options as buttons: one click stores the option.
#[component]
async fn option_list(
    cx: &Cx,
    name: &str,
    options: Vec<(&str, &str, &'static str)>,
    chosen: Option<&str>,
) -> Result<impl View> {
    Ok(view! {
        <div class="grid p-1">
            for (option, label, class) in options {
                <button
                    type="submit"
                    name=(name)
                    value=(option)
                    class="flex cursor-pointer items-center justify-between gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200"
                >
                    <span class=(class)>(label)</span>
                    if chosen == Some(option) {
                        icon(data: oxidt_icons::CHECK)
                    }
                </button>
            }
            if chosen.is_some() {
                <button
                    type="submit"
                    name=(name)
                    value=""
                    class="flex cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 text-base-content/55 hover:bg-base-200 focus-visible:bg-base-200"
                >
                    icon(data: oxidt_icons::CLOSE)
                    (t(cx, "Clear"))
                </button>
            }
        </div>
    }
    .boxed())
}
