//! A row as a page, as in Notion: its title, its properties as their cells show them (each
//! opening its cell's editor in place, as in the grid), "N more properties" when many are
//! empty, the body (the app's `child`, such as its Markdown editor), and a "…" menu with the
//! version history and the move to the trash when the app offers them. A value changed
//! underneath is not overwritten: each field posts the tag of what it showed (`base`), and
//! `db_script` shows the conflict at the field.
//!
//! The app supplies the database's routes as `base` (each field saves through
//! `{base}/rows/{row}/cells/{property}`, the title included; "Move to trash" posts
//! `action=delete` to `{base}/rows/{row}`), `back` (the view) and optionally `back_label`
//! (what the way back says, such as the database's name; "Back" without it), `history` (the
//! address that opens the row's history) and `trash` (whether the app has a trash).
//!
//! Without script one form posts every field at once to `{base}/rows/{row}` with the row's
//! `revision` and `base_{field}` tags ("Save row"); after a stale save the app renders it again
//! with `draft` (what was typed) and each changed field shows what it is now.

use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    CellDisplay, DatabaseRow, Id, NumberFormats, Property, PropertyKind, RelatedPage,
    UnreadableProperty, cell_display_in, raw_text, value_display_in, value_from_form, value_tag,
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{Child, View, ViewExt, component, view},
};

use super::db_cell::{db_cell, display_text};
use super::db_field::{db_field, field_name, has_field};
use super::db_grid::{current_choices, grid_cell};
use super::db_types::type_icon;
use super::notes_text::{t, t_core, time_zone};

/// More properties than this, and the empty ones past the first few collapse.
const MANY_PROPERTIES: usize = 8;
/// How many properties always show, filled or not.
const FIRST_PROPERTIES: usize = 5;

/// One property of a row shown as a page: its icon and name, and its value as its cell shows
/// it, edited in place.
#[component]
pub async fn row_property(
    cx: &Cx,
    base: &str,
    property: &Property,
    row: &DatabaseRow,
    related_pages: &BTreeMap<String, RelatedPage>,
    link_options: &HashMap<Id, Vec<(Id, String)>>,
    number_formats: &NumberFormats,
    related_href: Option<&str>,
    search: bool,
) -> Result<impl View> {
    let people = HashMap::new();
    Ok(view! {
        <div
            class="grid grid-cols-[7rem_minmax(0,1fr)] items-start gap-x-2 text-sm sm:grid-cols-[10rem_minmax(0,1fr)]"
        >
            <span
                class="flex min-h-9 min-w-0 items-center gap-1.5 text-base-content/55"
            >
                <span class="shrink-0">
                    icon(data: type_icon(property.kind.property_type()))
                </span>
                <span class="truncate">(&property.name)</span>
            </span>
            <div class="relative min-w-0 rounded-field">
                grid_cell(
                    id: "row",
                    base: base,
                    property: property,
                    row: row,
                    display: cell_display_in(
                        property,
                        row,
                        &people,
                        related_pages,
                        number_formats,
                        &time_zone(cx),
                    ),
                    row_href: None,
                    related_pages: related_pages,
                    link_options: Some(link_options),
                    related_href: related_href,
                    search: search,
                    page: true
                )
            </div>
        </div>
    }
    .boxed())
}

/// `key=value` pairs of a query string, decoded (`+` and `%XX`).
fn url_pairs(query: &str) -> Vec<(String, String)> {
    let decode = |text: &str| {
        let bytes = text.replace('+', " ").into_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%'
                && i + 2 < bytes.len()
                && let Ok(byte) =
                    u8::from_str_radix(&String::from_utf8_lossy(&bytes[i + 1..i + 3]), 16)
            {
                out.push(byte);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

/// A row as a page. See the module docs for what the app supplies.
#[component]
pub async fn db_row(
    cx: &Cx,
    base: &str,
    back: &str,
    #[default] back_label: Option<&str>,
    properties: &[Property],
    row: &DatabaseRow,
    related_pages: &BTreeMap<String, RelatedPage>,
    link_options: &HashMap<Id, Vec<(Id, String)>>,
    number_formats: &NumberFormats,
    #[default] unreadable: &[UnreadableProperty],
    #[default] draft: Option<&[(String, String)]>,
    #[default] history: Option<&str>,
    #[default] trash: bool,
    #[default] related_href: Option<&str>,
    #[default] search: bool,
    child: Child<'_>,
) -> Result<impl View> {
    let action = format!("{base}/rows/{}", row.id);
    // Without script, a relation's or reference's choices are a first page; a plain search
    // form per such property asks the page again with `find` (the property) and `q`, keeping
    // the view's own parameters.
    let (back_path, back_query) = back.split_once('?').unwrap_or((back, ""));
    let kept: Vec<(String, String)> = url_pairs(back_query)
        .into_iter()
        .filter(|(key, _)| !matches!(key.as_str(), "row" | "find" | "q"))
        .collect();
    let search_href = move |property: &Property| {
        search.then(|| format!("{base}/properties/{}/options", property.id))
    };
    let findable: Vec<&Property> = properties
        .iter()
        .filter(|p| {
            search
                && matches!(
                    p.kind,
                    PropertyKind::Relation(_) | PropertyKind::Reference(_)
                )
        })
        .collect();
    // What each field's editor shows (`value_tag`): a field save, or "Save row" naming them,
    // is refused if that value changed underneath.
    let tag_of = move |property: &Property| {
        if property.kind == PropertyKind::Title {
            value_tag(Some(&serde_json::Value::String(row.title.clone())))
        } else {
            value_tag(row.values.get(&property.id.to_string()))
        }
    };
    // After a refused "Save row" (the row changed meanwhile), what was typed comes back.
    let drafted = move |property: &Property| {
        draft.map(|draft| {
            let name = field_name(property);
            let given: Vec<&str> = draft
                .iter()
                .filter(|(key, _)| *key == name)
                .map(|(_, value)| value.as_str())
                .collect();
            value_from_form(&property.kind, &given)
        })
    };
    let title_value = draft
        .and_then(|draft| draft.iter().find(|(key, _)| key == "title"))
        .map_or_else(|| row.title.clone(), |(_, title)| title.clone());
    // Which properties show at once: with many, the filled ones and the first few; the rest
    // wait behind "N more properties" (only when that hides at least three).
    let listed: Vec<&Property> = properties
        .iter()
        .filter(|p| p.kind != PropertyKind::Title)
        .collect();
    let no_people = HashMap::new();
    // Filled as a reader sees it: an unticked box or a status's first option is a value.
    let filled = |property: &Property| {
        cell_display_in(
            property,
            row,
            &no_people,
            related_pages,
            number_formats,
            &time_zone(cx),
        )
        .shows_value()
    };
    let (mut shown, mut more): (Vec<&Property>, Vec<&Property>) = (Vec::new(), Vec::new());
    for (at, property) in listed.iter().enumerate() {
        if listed.len() <= MANY_PROPERTIES || at < FIRST_PROPERTIES || filled(property) {
            shown.push(property);
        } else {
            more.push(property);
        }
    }
    if more.len() < 3 {
        shown = listed.clone();
        more.clear();
    }
    // After a refused "Save row": each field changed underneath, as it shows now.
    let changed_now = move |property: &Property| -> Option<String> {
        let draft = draft?;
        let name = format!("base_{}", field_name(property));
        let (_, posted) = draft.iter().find(|(key, _)| *key == name)?;
        if *posted == tag_of(property) {
            return None;
        }
        Some(if property.kind == PropertyKind::Title {
            row.title.clone()
        } else {
            match value_display_in(
                property,
                row.values.get(&property.id.to_string()),
                &time_zone(cx),
            ) {
                CellDisplay::Empty => "empty".to_owned(),
                shown => display_text(cx, &shown),
            }
        })
    };
    // Each field saves on its own through the cell route, as a cell in the grid does.
    let saves: HashMap<Id, String> = properties
        .iter()
        .map(|property| (property.id, format!("{action}/cells/{}", property.id)))
        .collect();
    let title_property = properties.iter().find(|p| p.kind == PropertyKind::Title);
    let title_save = title_property
        .map(|p| saves[&p.id].clone())
        .unwrap_or_default();
    let title_as = title_property.map(field_name).unwrap_or_default();
    let people = HashMap::new();
    // The rows each relation can link to; a relation whose target is gone is shown only.
    // The app passes a first page of choices; the row's own come first, so they can be
    // unticked.
    let options: HashMap<Id, Vec<(Id, String)>> = properties
        .iter()
        .filter_map(|property| {
            let first = match &property.kind {
                PropertyKind::Relation(config) => link_options.get(&config.database_id)?,
                // A reference's choices are the app's, under the property's own id.
                PropertyKind::Reference(_) => link_options.get(&property.id)?,
                _ => return None,
            };
            let mut all = current_choices(property, row, related_pages);
            for (id, title) in first {
                if !all.iter().any(|(seen, _)| seen == id) {
                    all.push((*id, title.clone()));
                }
            }
            Some((property.id, all))
        })
        .collect();
    // What the properties without a field show, such as a formula's result.
    let computed: HashMap<Id, CellDisplay> = properties
        .iter()
        .filter(|property| !has_field(&property.kind) && !options.contains_key(&property.id))
        .map(|property| {
            let display = cell_display_in(
                property,
                row,
                &people,
                related_pages,
                number_formats,
                &time_zone(cx),
            );
            (property.id, display)
        })
        .collect();
    Ok(view! {
        <section class="mx-auto w-full max-w-3xl" aria-label=(t(cx, "Row"))>
            <div class="flex items-center justify-between">
                <a
                    href=(back)
                    class="flex min-w-0 items-center gap-1 text-sm text-base-content/55 hover:text-base-content"
                >
                    icon(data: oxidt_icons::LEFT)
                    <span class="truncate">
                        (back_label.map_or_else(|| t(cx, "Back"), str::to_owned))
                    </span>
                </a>
                // The row's "…": its history and the move to the trash, when the app has them.
                if history.is_some() || trash {
                    <button
                        type="button"
                        popovertarget="row-menu"
                        style="anchor-name: --row-menu"
                        aria-label=(t(cx, "Row actions"))
                        title=(t(cx, "Row actions"))
                        class="btn btn-ghost btn-sm btn-square font-normal text-base-content/60"
                    >
                        icon(data: oxidt_icons::MORE)
                    </button>
                    <div
                        id="row-menu"
                        popover="auto"
                        style="position-anchor: --row-menu"
                        class="popover popover-end w-64 text-sm"
                    >
                        if let Some(history) = history {
                            <a
                                href=(history)
                                class="flex items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200"
                            >
                                icon(data: oxidt_icons::HISTORY)
                                (t(cx, "Version history"))
                            </a>
                        }
                        if history.is_some() && trash {
                            <div class="my-1 border-t border-base-300"></div>
                        }
                        // A row moves at once: the app's notice says so and offers Undo.
                        if trash {
                            <form method="post" action=(&action)>
                                <button
                                    type="submit"
                                    name="action"
                                    value="delete"
                                    class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 text-start hover:bg-base-200"
                                >
                                    icon(data: oxidt_icons::TRASH)
                                    (t(cx, "Move to trash"))
                                </button>
                            </form>
                        }
                    </div>
                }
            </div>
            // With `db_script` the row reads as a page: the title saves as you type, and each
            // property shows its value as its cell does and opens that cell's editor in place.
            <div class="mt-4 hidden gap-3 [[data-js]_&]:grid">
                <form method="post" action=(&title_save) data-autosave="">
                    <input
                        type="hidden"
                        name="base"
                        value=(title_property.map(tag_of).unwrap_or_default())
                    >
                    <input
                        type="text"
                        name=(&title_as)
                        value=(&row.title)
                        maxlength="500"
                        placeholder=(t(cx, "Untitled"))
                        aria-label=(t(cx, "Title"))
                        class="w-full bg-transparent font-serif text-4xl font-medium outline-none placeholder:text-base-content/30"
                    >
                </form>
                // Swapped in from the server after each save, as a view is.
                <div
                    data-view-body=""
                    aria-label=(t(cx, "Properties"))
                    role="group"
                    class="grid"
                >
                    for property in &shown {
                        row_property(
                            base: base,
                            property: property,
                            row: row,
                            related_pages: related_pages,
                            link_options: link_options,
                            number_formats: number_formats,
                            related_href: related_href,
                            search: search
                        )
                    }
                    // Many properties: the empty ones past the first few wait behind one quiet
                    // line, as in Notion, so the body stays in sight. The browser remembers
                    // it open per database (`data-remember`).
                    if !more.is_empty() {
                        <details data-remember=(format!("oxidt-notes-more:{base}"))>
                            <summary
                                class="flex min-h-9 cursor-pointer list-none items-center gap-1.5 rounded-field text-sm text-base-content/55 hover:text-base-content [&::-webkit-details-marker]:hidden"
                            >
                                <span
                                    class="transition-transform [details[open]_&]:rotate-90"
                                >
                                    icon(data: oxidt_icons::RIGHT)
                                </span>
                                (if more.len() == 1 {
                                    t(cx, "1 more property")
                                } else {
                                    t(cx, "{n} more properties").replace(
                                        "{n}",
                                        &more.len().to_string(),
                                    )
                                })
                            </summary>
                            for property in &more {
                                row_property(
                                    base: base,
                                    property: property,
                                    row: row,
                                    related_pages: related_pages,
                                    link_options: link_options,
                                    number_formats: number_formats,
                                    related_href: related_href,
                                    search: search
                                )
                            }
                        </details>
                    }
                    for property in unreadable {
                        <div
                            class="grid grid-cols-[7rem_minmax(0,1fr)] items-start gap-x-2 text-sm sm:grid-cols-[10rem_minmax(0,1fr)]"
                        >
                            <span
                                class="flex min-h-9 min-w-0 items-center gap-1.5 text-base-content/55"
                            >
                                <span
                                    title=(t_core(cx, &property.reason))
                                    class="shrink-0 text-warning"
                                >
                                    icon(
                                        data: oxidt_icons::WARNING,
                                        label: t_core(cx, &property.reason)
                                    )
                                </span>
                                <span class="truncate">(&property.name)</span>
                            </span>
                            <span
                                class="min-h-9 px-2 py-2 text-base-content/50 [overflow-wrap:anywhere]"
                            >
                                if let Some(raw) = row.values.get(&property.id.to_string()) {
                                    (raw_text(raw))
                                }
                            </span>
                        </div>
                    }
                </div>
            </div>
            // Without script: one form, "Save row" posts every field at once, all or nothing.
            <form
                method="post"
                action=(&action)
                class="mt-4 grid gap-6 [[data-js]_&]:hidden"
            >
                // The revision this form shows: "Save row" refuses to overwrite a newer one.
                <input type="hidden" name="revision" value=(row.version.to_string())>
                for property in properties
                    .iter()
                    .filter(|p| has_field(&p.kind) || p.kind == PropertyKind::Title) {
                    <input
                        type="hidden"
                        name=(format!("base_{}", field_name(property)))
                        value=(tag_of(property))
                    >
                }
                <div>
                    <input
                        type="text"
                        name="title"
                        value=(&title_value)
                        maxlength="500"
                        placeholder=(t(cx, "Untitled"))
                        aria-label=(t(cx, "Title"))
                        autofocus=(true)
                        class="w-full bg-transparent font-serif text-4xl font-medium outline-none placeholder:text-base-content/30"
                    >
                    if let Some(now) = title_property.and_then(changed_now) {
                        <p class="text-xs text-base-content/60">
                            (t(cx, "Now: {value}").replace("{value}", &now))
                        </p>
                    }
                </div>
                <div class="grid">
                    for property in properties
                        .iter()
                        .filter(|p| p.kind != PropertyKind::Title) {
                        let drafted_value = drafted(property);
                        let value = drafted_value
                            .as_ref()
                            .or_else(|| row.values.get(&property.id.to_string()));
                        // After a stale save: what is stored now, beside what was typed.
                        let now = changed_now(property);
                        <div
                            class="grid items-center gap-x-4 border-b border-base-300 py-1.5 text-sm sm:grid-cols-[10rem_1fr]"
                        >
                            <span class="text-base-content/55">(&property.name)</span>
                            if let Some(options) = options.get(&property.id) {
                                let href = search_href(property);
                                <span
                                    class="block rounded-field border border-base-300 p-1"
                                >
                                    db_field(
                                        property: property,
                                        value: value,
                                        options: options,
                                        search: href.as_deref()
                                    )
                                </span>
                            } else if has_field(&property.kind) {
                                // One grid cell: the field and its note on a value not valid.
                                <div class="grid min-w-0 gap-1">
                                    db_field(property: property, value: value)
                                    if let Some(now) = &now {
                                        <p class="text-xs text-base-content/60">
                                            (t(cx, "Now: {value}").replace("{value}", now))
                                        </p>
                                    }
                                </div>
                            } else {
                                <span class="min-h-8 py-1">
                                    db_cell(display: &computed[&property.id])
                                </span>
                            }
                        </div>
                    }
                    // Properties that cannot be read: their stored values, read-only.
                    for property in unreadable {
                        <div
                            class="grid items-center gap-x-4 border-b border-base-300 py-1.5 text-sm sm:grid-cols-[10rem_1fr]"
                        >
                            <span class="flex items-center gap-1 text-base-content/55">
                                (&property.name)
                                <span
                                    title=(t_core(cx, &property.reason))
                                    class="text-warning"
                                >
                                    icon(
                                        data: oxidt_icons::WARNING,
                                        label: t_core(cx, &property.reason)
                                    )
                                </span>
                            </span>
                            <span
                                class="min-h-8 py-1 text-base-content/50 [overflow-wrap:anywhere]"
                            >
                                if let Some(raw) = row.values.get(&property.id.to_string()) {
                                    (raw_text(raw))
                                }
                            </span>
                        </div>
                    }
                </div>
                <div class="flex gap-2 [[data-js]_&]:hidden">
                    <button type="submit" class="btn btn-primary btn-sm">
                        (t(cx, "Save row"))
                    </button>
                </div>
            </form>
            for property in &findable {
                <form
                    method="get"
                    action=(back_path)
                    role="search"
                    class="mt-3 flex items-center gap-2 text-sm [[data-js]_&]:hidden"
                >
                    for (key, value) in &kept {
                        <input type="hidden" name=(key) value=(value)>
                    }
                    <input type="hidden" name="row" value=(row.id.to_string())>
                    <input type="hidden" name="find" value=(property.id.to_string())>
                    <input
                        type="search"
                        name="q"
                        aria-label=(t(cx, "Find for {name}").replace(
                            "{name}",
                            &property.name,
                        ))
                        placeholder=(t(cx, "Find for {name}").replace(
                            "{name}",
                            &property.name,
                        ))
                        class="input input-sm w-full"
                    >
                    <button type="submit" class="btn btn-sm">(t(cx, "Find"))</button>
                </form>
            }
            // The body: the app's own editor (`child`).
            <div class="mt-8">(child)</div>
        </section>
    }
    .boxed())
}
