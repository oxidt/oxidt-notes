use oxidt_notes_core::{DatabaseView, Id, Property, ViewType, board::groupable};
use topcoat::{
    Result,
    context::Cx,
    icon::{IconData, icon},
    view::{View, ViewExt, component, view},
};

use super::db_menu::db_menu;
use super::db_properties::db_properties;
use super::db_property_edit::EditContext;
use super::notes_text::{t, t_core};

// Labels: English keys, translated where they are shown (`notes_text::t`).
/// The view types in the add-view menu, in its order, with their names and whether this
/// registry renders them yet; the others show as "Soon".
pub const VIEW_TYPES: [(Option<ViewType>, &str, bool); 8] = [
    (Some(ViewType::Table), "Table", true),
    (Some(ViewType::Board), "Board", true),
    (Some(ViewType::List), "List", true),
    (Some(ViewType::Gallery), "Gallery", false),
    (Some(ViewType::Calendar), "Calendar", false),
    (Some(ViewType::Timeline), "Timeline", false),
    (Some(ViewType::Chart), "Chart", false),
    (Some(ViewType::Form), "Form", false),
];

/// What a view is called: its name, or for a view nobody named its type, translated.
fn view_name(cx: &Cx, view: &DatabaseView) -> String {
    if view.name.trim().is_empty() {
        t(cx, view.view_type.label())
    } else {
        view.name.clone()
    }
}

/// The Oxidt icon of a view type. Older callers pass `None` for the chart icon.
pub fn view_icon(view_type: Option<ViewType>) -> IconData {
    match view_type {
        Some(ViewType::Table) => oxidt_icons::TABLE,
        Some(ViewType::Board) => oxidt_icons::BOARD,
        Some(ViewType::List) => oxidt_icons::LIST,
        Some(ViewType::Gallery) => oxidt_icons::GRID,
        Some(ViewType::Calendar) => oxidt_icons::PLANNER,
        Some(ViewType::Timeline) => oxidt_icons::TIMELINE,
        Some(ViewType::Form) => oxidt_icons::FORM,
        Some(ViewType::Chart) | None => oxidt_icons::CHART,
    }
}

/// A database's view tabs, as in Notion: one tab per view with its type icon and name, the
/// current one underlined; the current tab's "…" menu (Rename, Properties, Group by for a
/// board, Duplicate, Delete); and a "+" that opens the add-view menu, a grid of view types.
/// The tabs scroll sideways when they do not fit. Native popovers, no script.
///
/// `href`, completed with a view id, selects a view (`?view=`). `id` prefixes the popover ids.
/// The forms post to:
///
/// - `{base}/views`: add a view, `type` (a `ViewType` name);
/// - `{base}/views/{view}`: `action` is `rename` (`name`), `duplicate`, `delete`, `properties`
///   (see `db_properties`), `group_by` (`property`) or `hide_empty` (`on` or nothing).
///
/// Delete is offered only while there is more than one view.
#[component]
pub async fn db_views(
    cx: &Cx,
    id: &str,
    base: &str,
    href: &str,
    views: &[DatabaseView],
    current: Id,
    properties: &[Property],
    #[default] edit: Option<&EditContext>,
    #[default] charts: bool,
) -> Result<impl View> {
    let view = views.iter().find(|view| view.id == current);
    let add_menu = format!("{id}-add-view");
    let add_action = format!("{base}/views");
    let view_action = view.map(|view| format!("{base}/views/{}", view.id));
    Ok(view! {
        <nav
            aria-label=(t(cx, "Views"))
            class="flex min-w-0 flex-1 items-center gap-1 self-stretch overflow-x-auto overflow-y-hidden [scrollbar-width:none] max-sm:basis-full max-sm:border-b max-sm:border-base-300"
        >
            for tab in views {
                if tab.id == current {
                    <span
                        class="flex shrink-0 items-center max-sm:min-h-11 gap-1 self-stretch border-b-2 border-base-content"
                    >
                        <a
                            href=(format!("{href}{}", tab.id))
                            aria-current="page"
                            class="flex items-center gap-1.5 px-1 py-1 text-sm font-medium"
                        >
                            icon(data: view_icon(Some(tab.view_type)))
                            (view_name(cx, tab))
                            if let Some(note) = edit.and_then(
                                |edit| edit.broken.get(&tab.id),
                            ) {
                                <span title=(t_core(cx, note)) class="text-warning">
                                    icon(data: oxidt_icons::WARNING, label: t_core(cx, note))
                                </span>
                            }
                        </a>
                        <button
                            type="button"
                            popovertarget=(format!("{id}-view-menu"))
                            style=(format!("anchor-name: --{id}-view-menu"))
                            aria-label=(t(cx, "{name} view settings").replace(
                                "{name}",
                                &view_name(cx, tab),
                            ))
                            title=(t(cx, "View settings"))
                            class="btn btn-ghost btn-xs btn-square max-sm:size-10 [@media(pointer:coarse)]:size-10 font-normal text-base-content/60"
                        >
                            icon(data: oxidt_icons::MORE)
                        </button>
                    </span>
                } else {
                    <a
                        href=(format!("{href}{}", tab.id))
                        class="flex shrink-0 items-center max-sm:min-h-11 gap-1.5 px-1 py-2 text-sm text-base-content/60 hover:text-base-content"
                    >
                        icon(data: view_icon(Some(tab.view_type)))
                        (view_name(cx, tab))
                        if let Some(note) = edit.and_then(
                            |edit| edit.broken.get(&tab.id),
                        ) {
                            <span title=(t_core(cx, note)) class="text-warning">
                                icon(data: oxidt_icons::WARNING, label: note.as_str())
                            </span>
                        }
                    </a>
                }
            }
            <button
                type="button"
                popovertarget=(&add_menu)
                style=(format!("anchor-name: --{add_menu}"))
                aria-label=(t(cx, "Add a view"))
                title=(t(cx, "Add a view"))
                class="btn btn-ghost btn-sm btn-square shrink-0 max-sm:size-10 font-normal text-base-content/60"
            >
                icon(data: oxidt_icons::ADD)
            </button>
        </nav>
        db_menu(
            id: &add_menu,
            label: t(cx, "Add a view"),
            class: "w-80",
            <p class="px-1.5 pb-2 text-xs text-base-content/60">
                (t(cx, "Add a new view"))
            </p>
            <form method="post" action=(&add_action) class="grid grid-cols-4 gap-1">
                for (view_type, label, built) in VIEW_TYPES {
                    let built = built || (charts && view_type == Some(ViewType::Chart));
                    if let (Some(view_type), true) = (view_type, built) {
                        <button
                            type="submit"
                            name="type"
                            value=(view_type.as_str())
                            class="flex cursor-pointer flex-col items-center gap-1 rounded-field px-1 py-2.5 hover:bg-base-200 focus-visible:bg-base-200"
                        >
                            <span class="text-lg">
                                icon(data: view_icon(Some(view_type)))
                            </span>
                            (t(cx, label))
                        </button>
                    } else {
                        <span
                            aria-disabled="true"
                            class="flex flex-col items-center gap-0.5 rounded-field px-1 py-2.5 text-base-content/40"
                        >
                            <span class="text-lg">
                                icon(data: view_icon(view_type))
                            </span>
                            (label)
                            <span class="text-[0.625rem] leading-none">
                                (t(cx, "Soon"))
                            </span>
                        </span>
                    }
                }
            </form>
        )
        if let (Some(view), Some(action)) = (view, &view_action) {
            view_menu(
                id: id,
                action: action,
                view: view,
                last: views.len() < 2,
                properties: properties,
                edit: edit
            )
        }
    }
    .boxed())
}

/// The current view's "…" menu. Properties and Group by open in place of the menu (one
/// surface at a time): each is a `<details data-pane>` whose summary becomes "Back" while it
/// is open, and the menu's other items hide meanwhile. No script.
#[component]
async fn view_menu(
    cx: &Cx,
    id: &str,
    action: &str,
    view: &DatabaseView,
    last: bool,
    properties: &[Property],
    edit: Option<&EditContext>,
) -> Result<impl View> {
    let menu = format!("{id}-view-menu");
    let props = format!("{id}-view-properties");
    let panes = format!("{id}-view-pane");
    let is_board = view.view_type == ViewType::Board;
    let groupable: Vec<&Property> = properties.iter().filter(|p| groupable(&p.kind)).collect();
    let item = "flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200";
    // While a pane is open, everything else in the menu hides.
    let rest = "grid group-has-[details[data-pane][open]]/menu:hidden";
    let pane = "group/pane group-has-[details[data-pane][open]]/menu:not-open:hidden";
    let summary = "flex w-full cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200 group-open/pane:mb-1 group-open/pane:text-base-content/60 [&::-webkit-details-marker]:hidden";
    Ok(view! {
        db_menu(
            id: &menu,
            label: t(cx, "View settings"),
            class: "group/menu w-64",
            <div class=(rest)>
                // Enter renames; without script there is no other way to submit one field.
                if let Some(note) = edit.and_then(|edit| edit.broken.get(&view.id)) {
                    <p class="px-2 pt-1 text-xs text-base-content/60">
                        (t_core(cx, note))
                    </p>
                }
                <form method="post" action=(action) class="p-1">
                    <input type="hidden" name="action" value="rename">
                    <input
                        type="text"
                        name="name"
                        value=(&view.name)
                        placeholder=(view_name(cx, view))
                        required=(true)
                        maxlength="200"
                        aria-label=(t(cx, "View name"))
                        class="input input-sm w-full"
                    >
                </form>
                <div class="my-1 border-t border-base-300"></div>
            </div>
            <details data-pane="properties" name=(&panes) class=(pane)>
                <summary class=(summary)>
                    <span class="group-open/pane:hidden">
                        icon(data: oxidt_icons::SETTINGS)
                    </span>
                    <span class="hidden group-open/pane:inline">
                        icon(data: oxidt_icons::LEFT, label: t(cx, "Back"))
                    </span>
                    (t(cx, "Properties"))
                </summary>
                db_properties(
                    id: &props,
                    action: action,
                    view: view,
                    properties: properties,
                    edit: edit
                )
            </details>
            if is_board {
                <details data-pane="group" name=(&panes) class=(pane)>
                    <summary class=(summary)>
                        <span class="group-open/pane:hidden">
                            icon(data: oxidt_icons::SPLIT)
                        </span>
                        <span class="hidden group-open/pane:inline">
                            icon(data: oxidt_icons::LEFT, label: t(cx, "Back"))
                        </span>
                        (t(cx, "Group by"))
                    </summary>
                    <form method="post" action=(action) data-pick="" class="grid">
                        <input type="hidden" name="action" value="group_by">
                        for property in &groupable {
                            <label
                                class="flex cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 has-[:focus-visible]:bg-base-200"
                            >
                                <input
                                    type="radio"
                                    name="property"
                                    value=(property.id.to_string())
                                    checked=(view.config.group_by == Some(property.id))
                                    class="radio radio-xs"
                                >
                                (&property.name)
                            </label>
                        }
                        <button
                            type="submit"
                            class="btn btn-sm mt-1 w-full [[data-js]_&]:hidden"
                        >
                            (t(cx, "Group"))
                        </button>
                    </form>
                </details>
            }
            <div class=(rest)>
                if is_board {
                    <form method="post" action=(action)>
                        <input type="hidden" name="action" value="hide_empty">
                        if !view.config.hide_empty_groups {
                            <input type="hidden" name="on" value="on">
                        }
                        <button type="submit" class=(item)>
                            if view.config.hide_empty_groups {
                                icon(data: oxidt_icons::SHOW)
                                (t(cx, "Show empty columns"))
                            } else {
                                icon(data: oxidt_icons::HIDE)
                                (t(cx, "Hide empty columns"))
                            }
                        </button>
                    </form>
                }
                <form method="post" action=(action)>
                    <button type="submit" name="action" value="duplicate" class=(item)>
                        icon(data: oxidt_icons::COPY)
                        (t(cx, "Duplicate view"))
                    </button>
                </form>
                if last {
                    <p class="flex items-center gap-2 px-2 py-1.5 text-base-content/40">
                        icon(data: oxidt_icons::TRASH)
                        (t(cx, "A database keeps at least one view."))
                    </p>
                } else {
                    <details>
                        <summary
                            class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 text-error hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                        >
                            icon(data: oxidt_icons::TRASH)
                            (t(cx, "Delete view"))
                        </summary>
                        <form
                            method="post"
                            action=(action)
                            class="grid gap-2 px-2 pt-1"
                        >
                            <p class="text-xs text-base-content/60">
                                (t(cx, "The rows stay; only this view goes."))
                            </p>
                            <button
                                type="submit"
                                name="action"
                                value="delete"
                                class="btn btn-error btn-sm"
                            >
                                (t(cx, "Delete view"))
                            </button>
                        </form>
                    </details>
                }
            </div>
        )
    }
    .boxed())
}
