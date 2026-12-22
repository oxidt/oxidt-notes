use oxidt_notes_core::{
    DatabaseView, FilterNode, FilterOperator, FilterRule, FilterValueKind, Id, NumberConfig,
    NumberFormats, Property, SortDirection, ViewConfig, filter_operators, number_config, numbers,
    rule_text, sortable,
};
use serde_json::Value;
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{Child, View, ViewExt, component, view},
};

use super::db_menu::{db_menu, property_search};
use super::db_property_edit::EditContext;
use super::db_types::type_icon;
use super::db_views::db_views;
use super::notes_text::{t, t_core, t_number};

/// The config of a view that is not in `views`: no sorts, no rules.
static EMPTY: std::sync::LazyLock<ViewConfig> = std::sync::LazyLock::new(ViewConfig::default);
static NO_FORMATS: std::sync::LazyLock<NumberFormats> =
    std::sync::LazyLock::new(NumberFormats::new);

/// The bar above a database view, as in Notion, in one row: the view tabs on the left
/// (`db_views`, scrolling sideways when they do not fit); Filter, Sort (icons only on phones),
/// a "…" menu and "New" on the right; and under it, only when there are any,
/// the current view's sort and filter rules, each removable. Filter, Sort and "…" open native
/// popovers, so the bar needs no script.
///
/// Pass the database's own actions, such as deleting it, as children: they fill the "…"
/// menu. `id` prefixes the popover ids and must be unique on the page; `href` and the view
/// routes are as for `db_views`. The forms post to routes under `base`:
///
/// - `{base}/rows`: add an empty row;
/// - `{base}/views/{view}/sort`: `action` `add` (`property`, `direction`: `asc`, `desc`; a
///   property sorted by already keeps its place), `up` or `remove` (`index`), or `clear`;
///   apply them with `ViewConfig::add_sort`, `move_sort`, `remove_sort`;
/// - `{base}/views/{view}/filter`: `property`, `operator` (a `FilterOperator` name) and
///   `value`; check the pair with `filter_value_kind` and read the value with `filter_value`.
///   With `index` (a rule reopened from its chip) the rule replaces the one at that place;
/// - `{base}/views/{view}/filter/remove`: `index`, the rule's place in the root filter group.
///
/// The filter menu offers, per property, only the conditions that fit its type. A number
/// rule's value is typed and shown in the property's format (`number_formats` holds the
/// rollups'): "is more than 20" on a percent means 20% and reads "is more than 20%".
/// With `edit`, the Properties picker offers each property's editor and deletion.
///
/// ```ignore
/// view! {
///     db_toolbar(id: "tasks", base: "/db/tasks", href: "?view=", views: &views, current: view.id, properties: &properties)
/// }
/// ```
#[component]
pub async fn db_toolbar(
    cx: &Cx,
    id: &str,
    base: &str,
    href: &str,
    views: &[DatabaseView],
    current: Id,
    properties: &[Property],
    #[default] number_formats: Option<&NumberFormats>,
    #[default] edit: Option<&EditContext>,
    #[default] row_href: Option<&str>,
    /// With a value (even empty), offer GET `?view=…&search=…`. The script updates as you type.
    #[default]
    search: Option<&str>,
    /// The app can render and save a chart view.
    #[default]
    charts: bool,
    #[default] child: Child<'_>,
) -> Result<impl View> {
    let formats = number_formats.unwrap_or(&NO_FORMATS);
    let view: &ViewConfig = match views.iter().find(|view| view.id == current) {
        Some(view) => &view.config,
        None => &EMPTY,
    };
    // The sorts by name, first applied first: "Due, ascending, then Name, descending".
    let sorts: Vec<(usize, &Property, SortDirection)> = view
        .sorts
        .iter()
        .enumerate()
        .filter_map(|(at, sort)| {
            let property = properties.iter().find(|p| p.id == sort.property_id)?;
            Some((at, property, sort.direction))
        })
        .collect();
    let sort_chip = (!sorts.is_empty()).then(|| {
        sorts
            .iter()
            .map(|(_, property, direction)| {
                format!("{}, {}", property.name, t(cx, direction.label()))
            })
            .collect::<Vec<_>>()
            .join(&t(cx, ", then "))
    });
    let chips = rule_chips(cx, view, properties, formats);
    let filterable: Vec<&Property> = properties
        .iter()
        .filter(|p| !filter_operators(p.kind.filter_type()).is_empty())
        .collect();
    let (filter_menu, sort_menu) = (format!("{id}-filter"), format!("{id}-sort"));
    let accordion = format!("{id}-filter-property");
    // Quiet text buttons; a rule in use makes its button full strength.
    let (square, label) = if search.is_some() {
        ("max-sm:btn-square", "max-sm:sr-only")
    } else {
        ("max-[23rem]:btn-square", "max-[23rem]:sr-only")
    };
    let (new_square, new_label) = if search.is_some() {
        ("max-[23rem]:btn-square", "max-[23rem]:sr-only")
    } else {
        ("", "")
    };
    let rule_class = |empty| {
        let color = if empty {
            "text-base-content/60"
        } else {
            "text-base-content"
        };
        format!("btn btn-ghost btn-sm font-normal max-sm:btn-md {square} {color}")
    };
    let filter_class = rule_class(chips.is_empty());
    let sort_class = rule_class(sorts.is_empty());
    let more_menu = format!("{id}-more");
    let new_action = format!("{base}/rows");
    let remove_action = format!("{base}/views/{current}/filter/remove");
    let sort_action = format!("{base}/views/{current}/sort");
    let filter_action = format!("{base}/views/{current}/filter");
    Ok(view! {
        // `data-view-bar`: `db_script` swaps it, with the view, after a change.
        <div data-view-bar="" class="grid grid-cols-[minmax(0,1fr)]">
            // On phones the tabs take a row of their own (scrolling sideways) and the
            // actions sit right-aligned under them, so neither is squeezed.
            <div
                class="flex flex-wrap items-center gap-x-1 border-b border-base-300 sm:flex-nowrap"
            >
                db_views(
                    id: id,
                    base: base,
                    href: href,
                    views: views,
                    current: current,
                    charts: charts,
                    properties: properties,
                    edit: edit
                )
                <div
                    class="ms-auto flex shrink-0 items-center gap-0.5 py-1 max-sm:has-[form[data-row-search]]:w-full sm:gap-1"
                >
                    if let Some(value) = search {
                        <form
                            method="get"
                            action=(base)
                            role="search"
                            data-row-search=""
                            class="input input-sm w-44 min-w-0 gap-1 px-2 max-sm:h-10 max-sm:flex-1 max-sm:text-base"
                        >
                            <input
                                type="hidden"
                                name="view"
                                value=(current.to_string())
                            >
                            <button
                                type="submit"
                                class="text-base-content/60"
                                aria-label=(t(cx, "Search rows"))
                            >
                                icon(data: oxidt_icons::SEARCH)
                            </button>
                            <input
                                type="search"
                                name="search"
                                id=(format!("{id}-search"))
                                value=(value)
                                aria-label=(t(cx, "Search rows"))
                                placeholder=(t(cx, "Search"))
                                class="min-w-0 grow"
                            >
                        </form>
                    }
                    <button
                        type="button"
                        popovertarget=(&filter_menu)
                        style=(format!("anchor-name: --{filter_menu}"))
                        class=(filter_class)
                    >
                        icon(data: oxidt_icons::FILTER)
                        <span class=(label)>(t(cx, "Filter"))</span>
                    </button>
                    db_menu(
                        id: &filter_menu,
                        label: t(cx, "Filter"),
                        class: "popover-end w-72 max-sm:has-[input[data-filter]]:h-[min(36rem,85dvh)]",
                        <p class="px-2 pt-1 pb-2 text-xs text-base-content/60">
                            (t(cx, "Show rows where…"))
                        </p>
                        <div data-picker="">
                            if filterable.len() > 5 {
                                property_search()
                            }
                            for property in &filterable {
                                <details
                                    data-option=(&property.name)
                                    name=(&accordion)
                                    class="group/rule"
                                >
                                    <summary
                                        class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 group-open/rule:bg-base-200 [&::-webkit-details-marker]:hidden"
                                    >
                                        <span class="text-base-content/60">
                                            icon(data: type_icon(property.kind.property_type()))
                                        </span>
                                        <span class="min-w-0 flex-1 wrap-anywhere">
                                            (&property.name)
                                        </span>
                                        <span
                                            class="text-base-content/50 group-open/rule:rotate-90"
                                        >
                                            icon(data: oxidt_icons::RIGHT)
                                        </span>
                                    </summary>
                                    filter_form(
                                        action: &filter_action,
                                        property: property,
                                        number: number_config(property, formats)
                                    )
                                </details>
                            }
                        </div>
                    )
                    <button
                        type="button"
                        popovertarget=(&sort_menu)
                        style=(format!("anchor-name: --{sort_menu}"))
                        class=(sort_class)
                    >
                        icon(data: oxidt_icons::SORT)
                        <span class=(label)>(t(cx, "Sort"))</span>
                    </button>
                    db_menu(
                        id: &sort_menu,
                        label: t(cx, "Sort"),
                        class: "popover-end w-64",
                        sort_menu(
                            action: &sort_action,
                            sorts: &sorts,
                            properties: properties
                        )
                    )
                    <button
                        type="button"
                        popovertarget=(&more_menu)
                        style=(format!("anchor-name: --{more_menu}"))
                        aria-label=(t(cx, "More actions"))
                        title=(t(cx, "More actions"))
                        class="btn btn-ghost btn-sm btn-square text-base-content/60 max-sm:btn-md"
                    >
                        icon(data: oxidt_icons::MORE)
                    </button>
                    db_menu(
                        id: &more_menu,
                        label: t(cx, "More actions"),
                        class: "popover-end w-64",
                        (child)
                    )
                    <form
                        method="post"
                        action=(&new_action)
                        data-json=""
                        data-new-row=(row_href.unwrap_or_default())
                    >
                        <button
                            type="submit"
                            class=(format!(
                                "btn btn-primary btn-sm ms-1 max-sm:btn-md {new_square}",
                            ))
                        >
                            icon(data: oxidt_icons::ADD)
                            <span class=(new_label)>(t(cx, "New"))</span>
                        </button>
                    </form>
                </div>
            </div>
            if sort_chip.is_some() || !chips.is_empty() {
                <div class="flex flex-wrap items-center gap-2 py-2 text-xs">
                    if let Some(text) = &sort_chip {
                        <form
                            method="post"
                            action=(&sort_action)
                            class="badge badge-soft max-w-full min-w-0 gap-1 [&>svg]:shrink-0"
                        >
                            icon(data: oxidt_icons::SORT)
                            <span class="min-w-0 truncate">(text)</span>
                            <input type="hidden" name="action" value="clear">
                            <button
                                type="submit"
                                aria-label=(t(cx, "Remove the sort"))
                                class="cursor-pointer"
                            >
                                icon(data: oxidt_icons::CLOSE)
                            </button>
                        </form>
                    }
                    for (index, text, property, rule) in &chips {
                        // The chip reopens its rule, filled in; the cross removes it.
                        let rule_menu = format!("{id}-rule-{index}");
                        // One unit: the chip never wraps between its text and its cross; a
                        // long rule truncates instead.
                        <span class="inline-flex max-w-full min-w-0">
                            <button
                                type="button"
                                popovertarget=(&rule_menu)
                                style=(format!("anchor-name: --{rule_menu}"))
                                aria-label=(t(cx, "Change filter: {rule}").replace(
                                    "{rule}",
                                    text,
                                ))
                                class="badge badge-soft min-w-0 shrink cursor-pointer gap-1 rounded-e-none pe-0.5 [&>svg]:shrink-0"
                            >
                                icon(data: oxidt_icons::FILTER)
                                <span class="min-w-0 truncate">(text)</span>
                            </button>
                            db_menu(
                                id: &rule_menu,
                                label: property.name.clone(),
                                class: "w-72",
                                filter_form(
                                    action: &filter_action,
                                    property: property,
                                    number: number_config(property, formats),
                                    rule: Some(*rule),
                                    index: Some(*index)
                                )
                            )
                            <form
                                method="post"
                                action=(&remove_action)
                                class="badge badge-soft shrink-0 gap-1 rounded-s-none ps-0.5"
                            >
                                <input
                                    type="hidden"
                                    name="index"
                                    value=(index.to_string())
                                >
                                <button
                                    type="submit"
                                    aria-label=(t(cx, "Remove filter: {rule}").replace(
                                        "{rule}",
                                        text,
                                    ))
                                    class="cursor-pointer"
                                >
                                    icon(data: oxidt_icons::CLOSE)
                                </button>
                            </form>
                        </span>
                    }
                </div>
            }
        </div>
    }
    .boxed())
}

/// A new rule for one property: the conditions that fit it, and a value input. It posts to
/// `action` with `property`, `operator` and `value`; the column menus of `db_grid` use it too.
/// A number is typed in its `number` format, read with `filter_value`. The form is
/// `data-json="reload"`, for a script that keeps it open with the reason on a refusal.
#[component]
pub async fn filter_form(
    cx: &Cx,
    action: &str,
    property: &Property,
    #[default] number: Option<&NumberConfig>,
    #[default] rule: Option<&FilterRule>,
    #[default] index: Option<usize>,
) -> Result<impl View> {
    let hint = number.and_then(numbers::suffix_hint);
    // A rule reopened from its chip: its condition and value, as they were typed.
    let operator = rule.map(|rule| rule.operator);
    let current = rule.map(|rule| &rule.value);
    let text = match current {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(n)) => n.as_f64().map_or_else(String::new, |n| {
            t_number(
                cx,
                &match number {
                    Some(config) => numbers::edit_text(n, config),
                    None => n.to_string(),
                },
            )
        }),
        _ => String::new(),
    };
    let chosen: Vec<String> = match current {
        Some(Value::Array(ids)) => ids
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    let ticked = !matches!(current, Some(Value::Bool(false)));
    let operators = filter_operators(property.kind.filter_type());
    // Within one property type every condition takes the same kind of value, or none.
    let value = operators
        .iter()
        .map(|(_, kind)| *kind)
        .find(|kind| *kind != FilterValueKind::Nothing);
    let options = property.kind.options();
    Ok(view! {
        <form
            method="post"
            action=(action)
            data-json="reload"
            class="grid gap-2 px-2 py-2"
        >
            <input type="hidden" name="property" value=(property.id.to_string())>
            if let Some(index) = index {
                <input type="hidden" name="index" value=(index.to_string())>
            }
            <select
                name="operator"
                aria-label=(t(cx, "Condition"))
                class="select select-sm w-full"
            >
                for (each, _) in &operators {
                    <option
                        value=(operator_name(*each))
                        selected=(operator == Some(*each))
                    >
                        (t(cx, each.label()))
                    </option>
                }
            </select>
            match value {
                Some(FilterValueKind::Number) => {
                    <label class="input input-sm w-full">
                        <input
                            type="text"
                            inputmode="decimal"
                            name="value"
                            value=(&text)
                            aria-label=(t(cx, "Value"))
                            class="grow"
                        >
                        if let Some(hint) = &hint {
                            <span class="text-base-content/50">(hint)</span>
                        }
                    </label>
                }
                Some(FilterValueKind::Date) => {
                    <input
                        type="date"
                        name="value"
                        value=(&text)
                        aria-label=(t(cx, "Value"))
                        class="input input-sm w-full"
                    >
                }
                Some(FilterValueKind::Bool) => {
                    <select
                        name="value"
                        aria-label=(t(cx, "Value"))
                        class="select select-sm w-full"
                    >
                        <option value="true" selected=(ticked)>
                            (t(cx, "ticked"))
                        </option>
                        <option value="false" selected=(!ticked)>
                            (t(cx, "not ticked"))
                        </option>
                    </select>
                }
                Some(FilterValueKind::Ids) => {
                    <select
                        name="value"
                        aria-label=(t(cx, "Value"))
                        class="select select-sm w-full"
                    >
                        for (id, name) in &options {
                            <option
                                value=(*id)
                                selected=(chosen.iter().any(|c| c == id))
                            >
                                (*name)
                            </option>
                        }
                    </select>
                }
                Some(_) => {
                    <input
                        type="text"
                        name="value"
                        value=(&text)
                        aria-label=(t(cx, "Value"))
                        class="input input-sm w-full"
                    >
                }
                None => {

                }
            }
            <p data-form-error="" role="alert" class="hidden text-xs text-error"></p>
            <button type="submit" class="btn btn-primary btn-sm">
                if index.is_some() {
                    (t(cx, "Change filter"))
                } else {
                    (t(cx, "Add filter"))
                }
            </button>
        </form>
    }
    .boxed())
}

fn operator_name(operator: FilterOperator) -> String {
    serde_json::to_value(operator)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The Sort menu: the view's sorts in the order they apply, each with its direction, a move
/// up and a remove; then a property and a direction to sort by too. Without sorts rows show
/// in the order they were added. Every change is a form POST to `action` (see `db_toolbar`).
#[component]
async fn sort_menu(
    cx: &Cx,
    action: &str,
    sorts: &[(usize, &Property, SortDirection)],
    properties: &[Property],
) -> Result<impl View> {
    let sorted: Vec<Id> = sorts.iter().map(|(_, property, _)| property.id).collect();
    let more: Vec<&Property> = properties
        .iter()
        .filter(|p| sortable(&p.kind) && !sorted.contains(&p.id))
        .collect();
    let item = "btn btn-ghost btn-xs btn-square [@media(pointer:coarse)]:size-10 font-normal text-base-content/60";
    Ok(view! {
        <div class="grid gap-2">
            if sorts.is_empty() {
                <p class="px-1 text-xs text-base-content/60">
                    (t(cx, "No sort: rows show in the order they were added."))
                </p>
            } else {
                <ol class="grid gap-1">
                    for (at, property, direction) in sorts {
                        let index = at.to_string();
                        let other = match direction {
                            SortDirection::Asc => "desc",
                            SortDirection::Desc => "asc",
                        };
                        <li class="flex items-center gap-1">
                            <span class="min-w-0 flex-1 truncate px-1">
                                (&property.name)
                            </span>
                            <form method="post" action=(action)>
                                <input type="hidden" name="action" value="add">
                                <input
                                    type="hidden"
                                    name="property"
                                    value=(property.id.to_string())
                                >
                                <input type="hidden" name="direction" value=(other)>
                                <button
                                    type="submit"
                                    aria-label=(t(cx, "{name}: {direction}, switch")
                                        .replace("{direction}", &t(cx, direction.label()))
                                        .replace("{name}", &property.name))
                                    class="btn btn-ghost btn-xs font-normal"
                                >
                                    (t(cx, direction.label()))
                                </button>
                            </form>
                            <form method="post" action=(action)>
                                <input type="hidden" name="index" value=(&index)>
                                if *at > 0 {
                                    <button
                                        type="submit"
                                        name="action"
                                        value="up"
                                        aria-label=(t(cx, "Apply {name} earlier").replace(
                                            "{name}",
                                            &property.name,
                                        ))
                                        class=(item)
                                    >
                                        icon(data: oxidt_icons::UP)
                                    </button>
                                }
                                <button
                                    type="submit"
                                    name="action"
                                    value="remove"
                                    aria-label=(t(cx, "Stop sorting by {name}").replace(
                                        "{name}",
                                        &property.name,
                                    ))
                                    class=(item)
                                >
                                    icon(data: oxidt_icons::CLOSE)
                                </button>
                            </form>
                        </li>
                    }
                </ol>
            }
            if !more.is_empty() {
                <form
                    method="post"
                    action=(action)
                    class="grid gap-2 border-t border-base-300 pt-2"
                >
                    <input type="hidden" name="action" value="add">
                    <select
                        name="property"
                        aria-label=(if sorts.is_empty() {
                            t(cx, "Sort by")
                        } else {
                            t(cx, "Then sort by")
                        })
                        class="select select-sm w-full"
                    >
                        for property in &more {
                            <option value=(property.id.to_string())>
                                (&property.name)
                            </option>
                        }
                    </select>
                    <fieldset
                        aria-label=(t(cx, "Direction"))
                        class="grid grid-cols-2 gap-1 rounded-field bg-base-200 p-1"
                    >
                        for (value, label) in [
                            ("asc", t(cx, "Ascending")),
                            ("desc", t(cx, "Descending")),
                        ] {
                            <label
                                class="cursor-pointer rounded-field px-1 py-1 text-center text-xs has-checked:bg-base-100 has-checked:shadow-sm has-focus-visible:outline-2 max-sm:py-2 max-sm:text-sm"
                            >
                                <input
                                    type="radio"
                                    name="direction"
                                    value=(value)
                                    checked=(value == "asc")
                                    class="sr-only"
                                >
                                (label)
                            </label>
                        }
                    </fieldset>
                    <button type="submit" class="btn btn-sm">
                        if sorts.is_empty() {
                            (t(cx, "Sort"))
                        } else {
                            (t(cx, "Add sort"))
                        }
                    </button>
                </form>
            }
        </div>
    }
    .boxed())
}

/// The root group's rules as text: `(index, text)`.
fn rule_chips<'a>(
    cx: &Cx,
    view: &'a ViewConfig,
    properties: &'a [Property],
    formats: &NumberFormats,
) -> Vec<(usize, String, &'a Property, &'a FilterRule)> {
    view.filter
        .children
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            let FilterNode::Rule(rule) = node else {
                return None;
            };
            let property = properties.iter().find(|p| p.id == rule.property_id)?;
            let mut text = t_core(cx, &rule_text(property, rule, formats));
            // A number rule ends in its value as core wrote it (`1,234.5`): in the reader's
            // marks.
            if rule.value.is_number() {
                let english = rule_text(property, rule, formats);
                let lead = format!("{} {} ", property.name, rule.operator.label());
                if let Some(value) = english.strip_prefix(&lead)
                    && let Some(at) = text.rfind(value)
                {
                    text.replace_range(at..at + value.len(), &t_number(cx, value));
                }
            }
            Some((index, text, property, rule))
        })
        .collect()
}
