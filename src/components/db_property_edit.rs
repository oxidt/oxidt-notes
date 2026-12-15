use std::collections::HashMap;

use oxidt_notes_core::{
    DateFormat, Id, NumberFormat, OptionColor, Property, PropertyKind, PropertyType, RelationLimit,
    StatusGroup, StatusOption, TimeFormat, UnreadableProperty,
    edit::{Dependent, Usage, type_changes},
    formula, numbers,
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::db_add_property::{RollupSource, rollup_fields};
use super::db_cell::tag_class;
use super::db_types::{filled_by_app, type_icon, type_label};
use super::notes_text::t;

/// What the property editor needs besides the property: the database's routes and view, its
/// properties, and what a confirmation names. Build it once per page.
pub struct EditContext {
    /// The database's routes: `{base}/properties/{property}` takes the edits.
    pub base: String,
    /// The view shown, kept in the "review a type change" link.
    pub view: Id,
    /// This database's properties: formulas read with their names.
    pub properties: Vec<Property>,
    /// Value and option counts over all rows (`edit::Usage::of`).
    pub usage: Usage,
    /// What reads each property, by property id (`edit::dependents`).
    pub dependents: HashMap<Id, Vec<Dependent>>,
    /// Every database's name, for relations and what reads a property.
    pub databases: Vec<(Id, String)>,
    /// This database's relations with their targets' properties, for rollups.
    pub sources: Vec<RollupSource>,
    /// Formulas, relations and rollups broken by a deleted dependency, with the reason for
    /// people (`db_grid::lost_text`, a formula's error); views mark them. A view whose stored
    /// settings could not be read is listed here too, by its id; its tab is marked.
    pub broken: HashMap<Id, String>,
    /// Stored properties that could not be read: the grid shows each as a read-only column
    /// and the Properties picker lists it, marked, with only "Delete property".
    pub unreadable: Vec<UnreadableProperty>,
    /// What a reference can point at, as `(target, label)`: the app's own things (`("issue",
    /// "Issue")`). Empty offers no Reference type in "Add a property".
    pub references: Vec<(String, String)>,
}

impl EditContext {
    fn database_name(&self, tr: &dyn Fn(&str) -> String, id: Id) -> String {
        self.databases
            .iter()
            .find(|(database, _)| *database == id)
            .map_or_else(
                || tr("a deleted database"),
                |(_, name)| {
                    if name.is_empty() {
                        tr("Untitled")
                    } else {
                        name.clone()
                    }
                },
            )
    }

    /// The delete confirmation, through `tr` (`notes_text::t` for people, the English for an
    /// agent): "Delete Due and its values in 8 rows?".
    pub fn delete_question(&self, tr: &dyn Fn(&str) -> String, property: &Property) -> String {
        let rows = self.usage.values(property.id);
        let computed = matches!(
            property.kind,
            PropertyKind::Formula(_) | PropertyKind::Rollup(_) | PropertyKind::Button(_)
        );
        let text = match rows {
            _ if computed => tr("Delete {name}?"),
            0 => tr("Delete {name}? No row has a value in it."),
            1 => tr("Delete {name} and its value in 1 row?"),
            _ => tr("Delete {name} and its values in {rows} rows?"),
        };
        text.replace("{rows}", &rows.to_string())
            .replace("{name}", &property.name)
    }

    /// What else a deletion touches, one sentence each.
    pub fn delete_notes(&self, tr: &dyn Fn(&str) -> String, property: &Property) -> Vec<String> {
        self.dependents
            .get(&property.id)
            .into_iter()
            .flatten()
            .map(|dependent| match dependent {
                Dependent::Rollup { name, database } => {
                    tr("The rollup {name} in {database} reads it and will show nothing.")
                        .replace("{database}", &self.database_name(tr, *database))
                        .replace("{name}", name)
                }
                Dependent::Pair { name, database } => tr(
                    "Its other side, {name} in {database}, stays as a one-way relation with the links.",
                )
                .replace("{database}", &self.database_name(tr, *database))
                .replace("{name}", name),
                Dependent::Formula { name } => {
                    tr("The formula {name} reads it and will show an error.").replace("{name}", name)
                }
                Dependent::Grouping { view } => {
                    tr("The view {view} groups by it and will group by another property.")
                        .replace("{view}", view)
                }
                Dependent::Chart { view, metric } => {
                    let name = if view.is_empty() { tr("Chart") } else { view.clone() };
                    if *metric {
                        tr("The chart {view} will show row counts instead.").replace("{view}", &name)
                    } else {
                        tr("The chart {view} will lose its grouping.").replace("{view}", &name)
                    }
                }
            })
            .collect()
    }
}

const SECTION: &str = "grid gap-2 border-t border-base-300 px-1 pt-2 pb-1";
const LABEL: &str = "grid gap-1 text-xs text-base-content/60";

/// The editor of one property, for a pane of its column menu or a dialog: its name, the
/// settings of its type, a change of type and its deletion. Only the fields of the
/// property's type show; secondary actions sit behind `<details>`. Plain form POSTs, no
/// script needed.
///
/// For a script that saves each control in place: the root is `[data-property-edit]` with
/// `data-src`, the page that renders this editor as a dialog (`?edit=`), to swap in after an
/// option changes; forms that save a setting are `data-edit`, option forms `data-edit="swap"`;
/// the name field is `data-rename`. With the script running (`[data-js]` on the root
/// element), the Save, Rename and Add buttons hide.
///
/// Every form posts to `{base}/properties/{property}` with an `action`:
///
/// - `rename`: `name`;
/// - `number`: `format`, `currency` (a code or `other`), `other`, `unit`, `decimals`; read
///   them with `edit::number_config`;
/// - `date`: `date_format`, `time_format`;
/// - `formula`: `expression` (names in `prop("…")`; check it with `formula::checked`);
/// - `relation`: `limit` (`one` or empty), `two_way` (`on` or empty);
/// - `rollup`: the fields of `db_add_property::rollup_fields`;
/// - `option`: `op` (`rename`, `color`, `add`, `delete`, `up`, `down`, `group`) with `option`
///   (its id), `name`, `color` or `group`; apply it with `edit::edit_options`;
/// - `delete`: the property and its values.
///
/// "Change type" is a GET to `{base}` with `view`, `change` (the property id) and `to` (a
/// `PropertyType` name), for a page that shows the dry run (`convert`, `Conversion::counts`)
/// and asks before it posts `action=type` with `to`.
#[component]
pub async fn db_property_edit(
    cx: &Cx,
    id: &str,
    property: &Property,
    edit: &EditContext,
    #[default] error: Option<&str>,
) -> Result<impl View> {
    let action = format!("{}/properties/{}", edit.base, property.id);
    let property_type = property.kind.property_type();
    let is_title = property.kind == PropertyKind::Title;
    let changes = type_changes(&property.kind);
    let question = edit.delete_question(&|text| t(cx, text), property);
    let notes = edit.delete_notes(&|text| t(cx, text), property);
    let view_id = edit.view.to_string();
    let property_id = property.id.to_string();
    let date = match &property.kind {
        PropertyKind::Date(config)
        | PropertyKind::CreatedTime(config)
        | PropertyKind::LastEditedTime(config) => Some(config.clone()),
        _ => None,
    };
    let expression = match &property.kind {
        PropertyKind::Formula(config) => Some((
            formula::readable(&edit.properties, &config.expression),
            config.result_type.to_string(),
        )),
        _ => None,
    };
    let relation = match &property.kind {
        PropertyKind::Relation(config) => Some(config.clone()),
        _ => None,
    };
    let rollup = match &property.kind {
        PropertyKind::Rollup(config) => Some(config.clone()),
        _ => None,
    };
    let formula_preview = format!("{}/formula", edit.base);
    let options: Option<Vec<StatusOption>> = match &property.kind {
        PropertyKind::Select(list) | PropertyKind::MultiSelect(list) => Some(
            list.iter()
                .map(|option| StatusOption {
                    id: option.id.clone(),
                    name: option.name.clone(),
                    color: option.color,
                    group: StatusGroup::Todo,
                })
                .collect(),
        ),
        PropertyKind::Status(list) => Some(list.clone()),
        _ => None,
    };
    let is_status = matches!(property.kind, PropertyKind::Status(_));
    // The form of the type's settings, if it has one: the name field joins it, so a name
    // typed before Save is saved with the settings.
    let settings = match &property.kind {
        PropertyKind::Number(_)
        | PropertyKind::Date(_)
        | PropertyKind::CreatedTime(_)
        | PropertyKind::LastEditedTime(_)
        | PropertyKind::Formula(_) => true,
        PropertyKind::Relation(config) => config.primary,
        PropertyKind::Rollup(_) => !edit.sources.is_empty(),
        _ => false,
    }
    .then(|| format!("{id}-settings"));
    let src = format!("{}?view={}&edit={}", edit.base, edit.view, property.id);
    Ok(view! {
        <div
            data-property-edit=(&property_id)
            data-src=(&src)
            class="grid gap-1 text-sm"
        >
            if let Some(error) = error {
                <p
                    role="alert"
                    class="mx-1 rounded-field bg-error/10 px-2 py-1.5 text-xs text-error"
                >
                    (error)
                </p>
            }
            <div class="grid gap-1 p-1">
                if let Some(settings) = &settings {
                    <input
                        type="text"
                        name="name"
                        form=(settings)
                        data-rename=""
                        value=(&property.name)
                        required=(true)
                        maxlength="200"
                        aria-label=(t(cx, "Property name"))
                        class="input input-sm w-full"
                    >
                } else {
                    <form
                        method="post"
                        action=(&action)
                        data-edit=""
                        class="grid gap-1"
                    >
                        <input type="hidden" name="action" value="rename">
                        <input
                            type="text"
                            name="name"
                            data-rename=""
                            value=(&property.name)
                            required=(true)
                            maxlength="200"
                            aria-label=(t(cx, "Property name"))
                            class="input input-sm w-full"
                        >
                        <button
                            type="submit"
                            class="btn btn-sm w-full [[data-js]_&]:hidden"
                        >
                            (t(cx, "Rename"))
                        </button>
                    </form>
                }
                <p class="flex items-center gap-1.5 px-1 text-xs text-base-content/55">
                    icon(data: type_icon(property_type))
                    (t(cx, type_label(property_type)))
                    if let Some((_, result)) = &expression {
                        (format!(" · gives a {result}"))
                    }
                    if let PropertyKind::Reference(config) = &property.kind {
                        (format!(" · points at {}", config.target))
                    }
                    if filled_by_app(property_type) {
                        (t(cx, " · filled in by the app"))
                    }
                </p>
            </div>
            if let PropertyKind::Number(config) = &property.kind {
                number_fields(
                    form: settings.clone().unwrap_or_default(),
                    action: &action,
                    config: config
                )
            }
            if let Some(config) = &date {
                <form
                    id=(settings.as_deref().unwrap_or_default())
                    method="post"
                    action=(&action)
                    data-edit=""
                    class=(SECTION)
                >
                    <input type="hidden" name="action" value="date">
                    <label class=(LABEL)>
                        (t(cx, "Date format"))
                        <select name="date_format" class="select select-sm w-full">
                            <option
                                value="short"
                                selected=(config.date_format == DateFormat::Short)
                            >
                                (t(cx, "Full date (Nov 9, 2026)"))
                            </option>
                            <option
                                value="iso"
                                selected=(config.date_format == DateFormat::Iso)
                            >
                                (t(cx, "Year-month-day (2026-11-09)"))
                            </option>
                            <option
                                value="relative"
                                selected=(config.date_format == DateFormat::Relative)
                            >
                                (t(cx, "Relative (Today, Tomorrow)"))
                            </option>
                        </select>
                    </label>
                    <label class=(LABEL)>
                        (t(cx, "Time format"))
                        <select name="time_format" class="select select-sm w-full">
                            <option
                                value="24h"
                                selected=(config.time_format == TimeFormat::TwentyFourHour)
                            >
                                (t(cx, "24 hour (14:00)"))
                            </option>
                            <option
                                value="12h"
                                selected=(config.time_format == TimeFormat::TwelveHour)
                            >
                                (t(cx, "12 hour (2:00 PM)"))
                            </option>
                        </select>
                    </label>
                    <button type="submit" class="btn btn-sm [[data-js]_&]:hidden">
                        (t(cx, "Save"))
                    </button>
                </form>
            }
            if let Some((expression, _)) = &expression {
                <form
                    id=(settings.as_deref().unwrap_or_default())
                    method="post"
                    action=(&action)
                    data-edit=""
                    class=(SECTION)
                >
                    <input type="hidden" name="action" value="formula">
                    <label class=(LABEL)>
                        (t(cx, "Formula"))
                        <textarea
                            name="expression"
                            data-formula=(&formula_preview)
                            data-property=(&property_id)
                            rows="3"
                            maxlength="2000"
                            spellcheck="false"
                            class="textarea textarea-sm w-full font-mono"
                        >
                            (expression)
                        </textarea>
                        <span data-formula-status="" aria-live="polite" class="min-h-4"></span>
                    </label>
                    <button type="submit" class="btn btn-sm [[data-js]_&]:hidden">
                        (t(cx, "Save formula"))
                    </button>
                </form>
            }
            if let Some(config) = &relation {
                <form
                    id=(settings.as_deref().unwrap_or_default())
                    method="post"
                    action=(&action)
                    data-edit=""
                    class=(SECTION)
                >
                    <input type="hidden" name="action" value="relation">
                    <p class="text-xs text-base-content/60">
                        (t(cx, "Links to rows of {database}.").replace(
                            "{database}",
                            &edit.database_name(&|text| t(cx, text), config.database_id),
                        ))
                    </p>
                    if config.primary {
                        <label class="flex cursor-pointer items-center gap-2">
                            <input
                                type="checkbox"
                                name="limit"
                                value="one"
                                checked=(config.limit == RelationLimit::One)
                                class="checkbox checkbox-xs"
                            >
                            (t(cx, "Link one row at most"))
                        </label>
                        <label class="flex cursor-pointer items-center gap-2">
                            <input
                                type="checkbox"
                                name="two_way"
                                value="on"
                                checked=(config.synced_property_id.is_some())
                                class="checkbox checkbox-xs"
                            >
                            (t(cx, "Also show on {database}").replace(
                                "{database}",
                                &edit.database_name(&|text| t(cx, text), config.database_id),
                            ))
                        </label>
                        <button type="submit" class="btn btn-sm [[data-js]_&]:hidden">
                            (t(cx, "Save"))
                        </button>
                    } else {
                        <p class="text-xs text-base-content/60">
                            (t(
                                cx,
                                "This is the other side of a two-way relation. Its limit, and whether it shows here, are set on the first side.",
                            ))
                        </p>
                    }
                </form>
            }
            if let Some(current) = &rollup {
                <form
                    id=(settings.as_deref().unwrap_or_default())
                    method="post"
                    action=(&action)
                    data-edit=""
                    class=(SECTION)
                >
                    <input type="hidden" name="action" value="rollup">
                    rollup_fields(sources: &edit.sources, current: Some(current))
                    if !edit.sources.is_empty() {
                        <button type="submit" class="btn btn-sm [[data-js]_&]:hidden">
                            (t(cx, "Save"))
                        </button>
                    }
                </form>
            }
            if let Some(options) = &options {
                options_editor(
                    id: id,
                    action: &action,
                    property: property,
                    options: options,
                    status: is_status,
                    usage: &edit.usage
                )
            }
            if !changes.is_empty() {
                <details class="border-t border-base-300 pt-1">
                    <summary
                        class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                    >
                        icon(data: oxidt_icons::SORT)
                        (t(cx, "Change type"))
                    </summary>
                    <form
                        method="get"
                        action=(&edit.base)
                        class="grid gap-2 px-2 pt-1 pb-1"
                    >
                        <input type="hidden" name="view" value=(&view_id)>
                        <input type="hidden" name="change" value=(&property_id)>
                        <select
                            name="to"
                            aria-label=(t(cx, "New type"))
                            class="select select-sm w-full"
                        >
                            for other in &changes {
                                <option value=(other.as_str())>
                                    (t(cx, type_label(*other)))
                                </option>
                            }
                        </select>
                        <p class="text-xs text-base-content/55">
                            (t(
                                cx,
                                "You see what converts and what is cleared before anything changes.",
                            ))
                        </p>
                        <button type="submit" class="btn btn-sm">
                            (t(cx, "Review change"))
                        </button>
                    </form>
                </details>
            }
            if !is_title {
                <details class="border-t border-base-300 pt-1">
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
    }
    .boxed())
}

/// The second step of a deletion: what goes, what else it touches, and the button.
#[component]
pub async fn delete_confirm(
    cx: &Cx,
    action: String,
    question: String,
    notes: Vec<String>,
) -> Result<impl View> {
    Ok(view! {
        <form method="post" action=(&action) class="grid gap-2 px-2 pt-1 pb-1">
            <p>(&question)</p>
            for note in &notes {
                <p class="text-xs text-base-content/60">(note)</p>
            }
            <p class="text-xs text-base-content/55">
                (t(cx, "This cannot be undone."))
            </p>
            <button
                type="submit"
                name="action"
                value="delete"
                class="btn btn-error btn-sm"
            >
                (t(cx, "Delete property"))
            </button>
        </form>
    }
    .boxed())
}

/// A number's format, currency, unit and decimals. Each field shows only for the formats it
/// fits, through CSS `:has()`.
#[component]
async fn number_fields(
    cx: &Cx,
    form: String,
    action: &str,
    config: &oxidt_notes_core::NumberConfig,
) -> Result<impl View> {
    let format = config.format;
    let code = config.currency.as_deref().unwrap_or("EUR");
    let known = numbers::CURRENCIES.iter().any(|(known, _)| *known == code);
    let unit = config.unit.clone().unwrap_or_default();
    let decimals = config.decimals;
    // Literal classes, so Tailwind finds them. `^=number` covers both plain formats.
    let currency_class = "hidden gap-1 text-xs text-base-content/60 group-has-[option[value=currency]:checked]/number:grid";
    let other_class = "hidden gap-1 text-xs text-base-content/60 group-has-[option[value=other]:checked]/number:grid";
    let unit_class = "hidden gap-1 text-xs text-base-content/60 group-has-[option[value^=number]:checked]/number:grid";
    Ok(view! {
        <form
            id=(&form)
            method="post"
            action=(action)
            data-edit=""
            class=(format!("group/number {SECTION}"))
        >
            <input type="hidden" name="action" value="number">
            <label class=(LABEL)>
                (t(cx, "Number format"))
                <select name="format" class="select select-sm w-full">
                    <option value="number" selected=(format == NumberFormat::Number)>
                        (t(cx, "Number"))
                    </option>
                    <option
                        value="number_with_commas"
                        selected=(format == NumberFormat::NumberWithCommas)
                    >
                        (t(cx, "Number with commas"))
                    </option>
                    <option value="percent" selected=(format == NumberFormat::Percent)>
                        (t(cx, "Percent (type 20 for 20%)"))
                    </option>
                    <option
                        value="currency"
                        selected=(format == NumberFormat::Currency)
                    >
                        (t(cx, "Currency"))
                    </option>
                </select>
            </label>
            <label class=(currency_class)>
                (t(cx, "Currency"))
                <select name="currency" class="select select-sm w-full">
                    for (known_code, symbol) in numbers::CURRENCIES {
                        <option value=(known_code) selected=(known_code == code)>
                            (format!("{known_code} ({symbol})"))
                        </option>
                    }
                    <option value="other" selected=(!known)>(t(cx, "Other…"))</option>
                </select>
            </label>
            <label class=(other_class)>
                (t(cx, "Three-letter code"))
                <input
                    type="text"
                    name="other"
                    value=(if known { "" } else { code })
                    maxlength="3"
                    placeholder=(t(cx, "SEK"))
                    class="input input-sm w-full uppercase"
                >
            </label>
            <label class=(unit_class)>
                (t(cx, "Unit (optional)"))
                <input
                    type="text"
                    name="unit"
                    value=(&unit)
                    maxlength="12"
                    placeholder=(t(cx, "h, kg, km"))
                    class="input input-sm w-full"
                >
            </label>
            <label class=(LABEL)>
                (t(cx, "Decimal places"))
                <select name="decimals" class="select select-sm w-full">
                    <option value="" selected=(decimals.is_none())>
                        (t(cx, "As typed"))
                    </option>
                    for places in 0..=numbers::MAX_DECIMALS {
                        <option
                            value=(places.to_string())
                            selected=(decimals == Some(places))
                        >
                            (places.to_string())
                        </option>
                    }
                </select>
            </label>
            <button type="submit" class="btn btn-sm [[data-js]_&]:hidden">
                (t(cx, "Save"))
            </button>
        </form>
    }
    .boxed())
}

// Labels: English keys, translated where they are shown (`notes_text::t`).
fn group_label(group: StatusGroup) -> &'static str {
    match group {
        StatusGroup::Todo => "To do",
        StatusGroup::InProgress => "In progress",
        StatusGroup::Done => "Done",
    }
}

// Labels: English keys, translated where they are shown (`notes_text::t`).
fn color_label(color: OptionColor) -> &'static str {
    match color {
        OptionColor::Default => "Default",
        OptionColor::Gray => "Gray",
        OptionColor::Brown => "Brown",
        OptionColor::Orange => "Orange",
        OptionColor::Yellow => "Yellow",
        OptionColor::Green => "Green",
        OptionColor::Blue => "Blue",
        OptionColor::Purple => "Purple",
        OptionColor::Pink => "Pink",
        OptionColor::Red => "Red",
    }
}

/// The options of a select, multi-select or status: each renamed in place (Enter), its
/// colour, place, group and deletion behind its "…"; a new one at the end. A status lists
/// its options by group.
#[component]
async fn options_editor(
    cx: &Cx,
    id: &str,
    action: &str,
    property: &Property,
    options: &[StatusOption],
    status: bool,
    usage: &Usage,
) -> Result<impl View> {
    let groups: Vec<Option<StatusGroup>> = if status {
        StatusGroup::ALL.into_iter().map(Some).collect()
    } else {
        vec![None]
    };
    Ok(view! {
        <div class=(SECTION)>
            <p class="text-xs text-base-content/60">(t(cx, "Options"))</p>
            for group in &groups {
                if let Some(group) = group {
                    <p class="px-1 pt-1 text-xs font-medium text-base-content/55">
                        (t(cx, group_label(*group)))
                    </p>
                }
                <ul class="grid gap-0.5">
                    for (at, option) in options
                        .iter()
                        .enumerate()
                        .filter(|(_, o)| group.is_none_or(|g| o.group == g)) {
                        option_row(
                            id: format!("{id}-o{at}"),
                            action: action,
                            option: option,
                            status: status,
                            uses: usage.option(property.id, &option.id)
                        )
                    }
                </ul>
            }
            <form method="post" action=(action) data-edit="swap" class="flex gap-1">
                <input type="hidden" name="action" value="option">
                <input type="hidden" name="op" value="add">
                <input
                    type="text"
                    name="name"
                    required=(true)
                    maxlength="200"
                    data-new-option="1"
                    placeholder=(t(cx, "New option"))
                    aria-label=(t(cx, "New option"))
                    class="input input-sm min-w-0 flex-1"
                >
                if status {
                    <select
                        name="group"
                        aria-label=(t(cx, "Group"))
                        class="select select-sm w-28"
                    >
                        for group in StatusGroup::ALL {
                            <option value=(group.as_str())>
                                (t(cx, group_label(group)))
                            </option>
                        }
                    </select>
                }
                <button type="submit" class="btn btn-sm [[data-js]_&]:hidden">
                    (t(cx, "Add"))
                </button>
            </form>
        </div>
    }
    .boxed())
}

/// One option: its colour, its name (Enter renames), and behind "…" its colour swatches,
/// moving it, its group (a status's) and deleting it, which says how many rows it clears.
#[component]
async fn option_row(
    cx: &Cx,
    id: String,
    action: &str,
    option: &StatusOption,
    status: bool,
    uses: usize,
) -> Result<impl View> {
    let option_id = option.id.clone();
    let more = t(cx, "Options for {name}").replace("{name}", &option.name);
    let delete_text = match uses {
        0 => t(cx, "Delete {name}? No row uses it."),
        1 => t(cx, "Delete {name}? 1 row uses it; its value is cleared."),
        _ => t(
            cx,
            "Delete {name}? {rows} rows use it; their values are cleared.",
        ),
    }
    .replace("{rows}", &uses.to_string())
    .replace("{name}", &option.name);
    let item = "flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1 hover:bg-base-200 focus-visible:bg-base-200";
    Ok(view! {
        <li id=(&id) data-option=(&option.id) class="grid">
            <details class="group/option">
                <summary
                    class="flex list-none items-center gap-1 [&::-webkit-details-marker]:hidden"
                >
                    <span
                        aria-hidden="true"
                        class=(format!(
                            "{} size-3 shrink-0 rounded-full p-0 ring-1 ring-current/60",
                            tag_class(option.color),
                        ))
                    ></span>
                    <span class="sr-only">(t(cx, color_label(option.color)))</span>
                    <span class="min-w-0 flex-1 truncate px-1 py-1">
                        (&option.name)
                    </span>
                    <span
                        role="img"
                        aria-label=(&more)
                        class="cursor-pointer rounded-field px-1 py-1 text-base-content/50 hover:bg-base-200 hover:text-base-content"
                    >
                        icon(data: oxidt_icons::MORE)
                    </span>
                </summary>
                <div
                    class="mb-2 ms-4 grid gap-1 rounded-field border border-base-300 p-1.5"
                >
                    <form
                        method="post"
                        action=(action)
                        data-edit="swap"
                        class="flex gap-1"
                    >
                        <input type="hidden" name="action" value="option">
                        <input type="hidden" name="op" value="rename">
                        <input type="hidden" name="option" value=(&option_id)>
                        <input
                            type="text"
                            name="name"
                            value=(&option.name)
                            required=(true)
                            maxlength="200"
                            aria-label=(t(cx, "Option name"))
                            class="input input-sm min-w-0 flex-1"
                        >
                        <button type="submit" class="btn btn-sm [[data-js]_&]:hidden">
                            (t(cx, "Rename"))
                        </button>
                    </form>
                    <form
                        method="post"
                        action=(action)
                        data-edit="swap"
                        class="flex flex-wrap gap-1 py-1"
                    >
                        <input type="hidden" name="action" value="option">
                        <input type="hidden" name="op" value="color">
                        <input type="hidden" name="option" value=(&option_id)>
                        for color in OptionColor::ALL {
                            <button
                                type="submit"
                                name="color"
                                value=(color.as_str())
                                aria-pressed=(if color == option.color {
                                    "true"
                                } else {
                                    "false"
                                })
                                class=(format!(
                                    "{} cursor-pointer aria-pressed:outline-2 aria-pressed:outline-base-content/60",
                                    tag_class(color),
                                ))
                            >
                                (t(cx, color_label(color)))
                            </button>
                        }
                    </form>
                    <form
                        method="post"
                        action=(action)
                        data-edit="swap"
                        class="flex gap-1"
                    >
                        <input type="hidden" name="action" value="option">
                        <input type="hidden" name="option" value=(&option_id)>
                        <button
                            type="submit"
                            name="op"
                            value="up"
                            class="btn btn-ghost btn-xs"
                        >
                            icon(data: oxidt_icons::UP)
                            (t(cx, "Up"))
                        </button>
                        <button
                            type="submit"
                            name="op"
                            value="down"
                            class="btn btn-ghost btn-xs"
                        >
                            icon(data: oxidt_icons::DOWN)
                            (t(cx, "Down"))
                        </button>
                    </form>
                    if status {
                        <form
                            method="post"
                            action=(action)
                            data-edit="swap"
                            class="flex flex-wrap gap-1"
                        >
                            <input type="hidden" name="action" value="option">
                            <input type="hidden" name="op" value="group">
                            <input type="hidden" name="option" value=(&option_id)>
                            for group in StatusGroup::ALL {
                                if group != option.group {
                                    <button
                                        type="submit"
                                        name="group"
                                        value=(group.as_str())
                                        class="btn btn-ghost btn-xs"
                                    >
                                        (t(cx, "Move to {group}").replace(
                                            "{group}",
                                            &t(cx, group_label(group)),
                                        ))
                                    </button>
                                }
                            }
                        </form>
                    }
                    <details>
                        <summary
                            class=(format!(
                                "{item} text-error list-none [&::-webkit-details-marker]:hidden",
                            ))
                        >
                            icon(data: oxidt_icons::TRASH)
                            (t(cx, "Delete option"))
                        </summary>
                        <form
                            method="post"
                            action=(action)
                            data-edit="swap"
                            class="grid gap-2 px-2 pt-1"
                        >
                            <input type="hidden" name="action" value="option">
                            <input type="hidden" name="op" value="delete">
                            <input type="hidden" name="option" value=(&option_id)>
                            <p class="text-xs">(&delete_text)</p>
                            <button type="submit" class="btn btn-error btn-xs">
                                (t(cx, "Delete option"))
                            </button>
                        </form>
                    </details>
                </div>
            </details>
        </li>
    }
    .boxed())
}

/// The labels of a type change's dry run, for the confirmation a page shows.
pub fn type_change_text(
    cx: &Cx,
    property: &Property,
    to: PropertyType,
    converted: usize,
    cleared: usize,
) -> (String, String) {
    let question = t(cx, "Change {name} from {from} to {to}?")
        .replace("{from}", &t(cx, type_label(property.kind.property_type())))
        .replace("{to}", &t(cx, type_label(to)))
        .replace("{name}", &property.name);
    let converts = |n: usize| {
        if n == 1 {
            t(cx, "1 value converts")
        } else {
            t(cx, "{n} values convert").replace("{n}", &n.to_string())
        }
    };
    let cleared_text = |n: usize| {
        if n == 1 {
            t(cx, "1 value is cleared")
        } else {
            t(cx, "{n} values are cleared").replace("{n}", &n.to_string())
        }
    };
    let detail = match (converted, cleared) {
        (0, 0) => t(cx, "No row has a value in it, so nothing is converted."),
        (converted, 0) => {
            t(cx, "{converted}. Nothing is cleared.").replace("{converted}", &converts(converted))
        }
        (0, cleared) => {
            t(cx, "Nothing converts: {cleared}.").replace("{cleared}", &cleared_text(cleared))
        }
        (converted, cleared) => t(cx, "{converted}; {cleared}.")
            .replace("{converted}", &converts(converted))
            .replace("{cleared}", &cleared_text(cleared)),
    };
    (question, detail)
}
