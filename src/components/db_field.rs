use std::sync::atomic::{AtomicU64, Ordering};

use oxidt_notes_core::{
    Id, Property, PropertyKind, RelationLimit, accepts_value, numbers, raw_text,
};
use serde_json::Value;
use topcoat::{
    Result,
    context::Cx,
    view::{View, ViewExt, component, view},
};

use super::notes_text::{t, t_number};

/// The name of a property's form field: `p_{property id}`.
pub fn field_name(property: &Property) -> String {
    format!("p_{}", property.id)
}

/// Whether [`db_field`] renders an input for the kind. Titles are edited as the row's title;
/// relations, rollups, formulas, buttons, people, files, unique ids and the created and edited
/// properties are not form fields.
pub fn has_field(kind: &PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Select(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Status(_)
            | PropertyKind::Date(_)
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
    )
}

/// Ids of invalid-value notes, unique on a page.
static NOTE: AtomicU64 = AtomicU64::new(0);

/// The form input of one property, filled with the row's stored `value`.
///
/// Put it in a `<form>`; every input is named [`field_name`]. On submit, collect the values
/// of that name and pass them to `oxidt_notes_core::value_from_form`, then `parse_value`. A
/// number is a text field showing `numbers::edit_text` (a percent as its percentage); a
/// date sends its start, then its end; a multi-select sends one value per ticked option.
/// A relation renders `options`, its target's rows as `(id, title)`, to tick (a radio list
/// with "None" when it links one row at most). Renders nothing for another kind without a
/// field (see [`has_field`]). `autofocus` focuses the
/// first input when the page loads or the popover or dialog holding it opens.
///
/// A stored value that does not fit the property (text in a number, an option that is gone)
/// stays in the field as it is, marked `aria-invalid` and described by a note with its raw
/// text, so posting the form unchanged is refused rather than dropping it: change it or clear
/// it to fix it.
///
/// ```ignore
/// view! {
///     <label>
///         (&property.name)
///         db_field(property: property, value: row.values.get(&property.id.to_string()))
///     </label>
/// }
/// ```
#[component]
pub async fn db_field(
    cx: &Cx,
    property: &Property,
    value: Option<&Value>,
    #[default] autofocus: bool,
    #[default] options: &[(Id, String)],
    #[default] search: Option<&str>,
) -> Result<impl View> {
    let name = field_name(property);
    // A relation or a reference with a limit of one picks from a radio list with "None".
    let one = match &property.kind {
        PropertyKind::Relation(config) => config.limit == RelationLimit::One,
        PropertyKind::Reference(config) => config.limit == RelationLimit::One,
        _ => false,
    };
    let is_reference = matches!(property.kind, PropertyKind::Reference(_));
    // Relations are computed from their links, never stored as typed.
    let invalid = value.filter(|raw| {
        !matches!(property.kind, PropertyKind::Relation(_)) && !accepts_value(&property.kind, raw)
    });
    let raw = invalid.map(|raw| match raw {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    let note = invalid.map(|_| {
        format!(
            "oxidt-notes-invalid-{}",
            NOTE.fetch_add(1, Ordering::Relaxed)
        )
    });
    let flagged = invalid.map(|_| "true");
    let text: String = raw
        .clone()
        .unwrap_or_else(|| value.and_then(Value::as_str).unwrap_or_default().to_owned());
    let number = {
        let raw = raw.clone();
        move |config| {
            // In the reader's marks (`12,5` in German), read back with `value_from_form_in`.
            raw.clone()
                .unwrap_or_else(|| t_number(cx, &numbers::edit_value(value, config)))
        }
    };
    // An invalid multi-select keeps its unknown items ticked; anything else as one item.
    let unknown: Vec<String> = match (invalid, &property.kind) {
        (Some(Value::Array(items)), PropertyKind::MultiSelect(_)) => items
            .iter()
            .map(|item| match item {
                Value::String(id) if property.kind.has_option(id) => String::new(),
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .filter(|item| !item.is_empty())
            .collect(),
        (Some(_), _) => raw.clone().into_iter().collect(),
        _ => Vec::new(),
    };
    let chosen = move |id: &str| match value {
        Some(Value::String(one)) => one == id,
        Some(Value::Array(many)) => many.iter().any(|item| item == id),
        _ => false,
    };
    let point = {
        let raw = raw.clone();
        move |key: &str| -> String {
            match value.and_then(|value| value.get(key)) {
                Some(Value::String(text)) => text.clone(),
                None if key == "start" => raw.clone().unwrap_or_default(),
                None | Some(Value::Null) => String::new(),
                Some(other) => other.to_string(),
            }
        }
    };
    // A date input holds days only: a value with a time, or one that is not valid, is
    // edited as text.
    let date_type = if invalid.is_some() || point("start").contains('T') {
        "text"
    } else {
        "date"
    };
    Ok(view! {
        match &property.kind {
            PropertyKind::Text => {
                <input
                    type="text"
                    name=(&name)
                    aria-label=(&property.name)
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    autofocus=(autofocus)
                    value=(&text)
                    class="input input-sm w-full"
                >
            }
            PropertyKind::Url => {
                <input
                    type="url"
                    name=(&name)
                    aria-label=(&property.name)
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    autofocus=(autofocus)
                    value=(&text)
                    placeholder="https://"
                    class="input input-sm w-full"
                >
            }
            PropertyKind::Email => {
                <input
                    type="email"
                    name=(&name)
                    aria-label=(&property.name)
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    autofocus=(autofocus)
                    value=(&text)
                    class="input input-sm w-full"
                >
            }
            PropertyKind::Phone => {
                <input
                    type="tel"
                    name=(&name)
                    aria-label=(&property.name)
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    autofocus=(autofocus)
                    value=(&text)
                    class="input input-sm w-full"
                >
            }
            PropertyKind::Number(config) => {
                // Text, so `20%`, `20,5` and `12 kg` can be typed; a percent shows its
                // percentage (`numbers::edit_text`), with its mark after the field.
                if let Some(hint) = numbers::suffix_hint(config) {
                    <label class="input input-sm w-full">
                        <input
                            type="text"
                            inputmode="decimal"
                            name=(&name)
                            autofocus=(autofocus)
                            value=(number(config))
                            aria-label=(&property.name)
                            aria-invalid=(flagged)
                            aria-describedby=(note.as_deref())
                            class="grow"
                        >
                        <span class="text-base-content/50">(hint)</span>
                    </label>
                } else {
                    <input
                        type="text"
                        inputmode="decimal"
                        name=(&name)
                        aria-label=(&property.name)
                        aria-invalid=(flagged)
                        aria-describedby=(note.as_deref())
                        autofocus=(autofocus)
                        value=(number(config))
                        class="input input-sm w-full"
                    >
                }
            }
            PropertyKind::Select(options) => {
                <select
                    name=(&name)
                    aria-label=(&property.name)
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    autofocus=(autofocus)
                    class="select select-sm w-full"
                >
                    <option value=""></option>
                    for option in options {
                        <option value=(&option.id) selected=(chosen(&option.id))>
                            (&option.name)
                        </option>
                    }
                    for item in &unknown {
                        <option value=(item) selected=(true)>
                            (t(cx, "Not valid: {value}").replace(
                                "{value}",
                                &raw_text(&Value::String(item.clone())),
                            ))
                        </option>
                    }
                </select>
            }
            PropertyKind::Status(options) => {
                <select
                    name=(&name)
                    aria-label=(&property.name)
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    autofocus=(autofocus)
                    class="select select-sm w-full"
                >
                    <option value=""></option>
                    for option in options {
                        <option value=(&option.id) selected=(chosen(&option.id))>
                            (&option.name)
                        </option>
                    }
                    for item in &unknown {
                        <option value=(item) selected=(true)>
                            (t(cx, "Not valid: {value}").replace(
                                "{value}",
                                &raw_text(&Value::String(item.clone())),
                            ))
                        </option>
                    }
                </select>
            }
            PropertyKind::MultiSelect(options) => {
                <span
                    role="group"
                    aria-label=(&property.name)
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    class="flex flex-wrap gap-x-4 gap-y-1"
                >
                    for option in options {
                        <label class="flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                name=(&name)
                                value=(&option.id)
                                checked=(chosen(&option.id))
                                class="checkbox checkbox-sm"
                            >
                            (&option.name)
                        </label>
                    }
                    for item in &unknown {
                        <label class="flex items-center gap-2 text-sm text-warning">
                            <input
                                type="checkbox"
                                name=(&name)
                                value=(item)
                                checked=(true)
                                class="checkbox checkbox-sm"
                            >
                            (t(cx, "Not valid: {value}").replace(
                                "{value}",
                                &raw_text(&Value::String(item.clone())),
                            ))
                        </label>
                    }
                </span>
            }
            PropertyKind::Date(_) => {
                // Two equal inputs, labelled; leave End empty for a single date.
                <span class="grid grid-cols-2 gap-2">
                    <label class="grid min-w-0 gap-1 text-xs text-base-content/60">
                        (t(cx, "Start"))
                        <input
                            type=(date_type)
                            name=(&name)
                            aria-label=(t(cx, "{name}, start").replace(
                                "{name}",
                                &property.name,
                            ))
                            aria-invalid=(flagged)
                            aria-describedby=(note.as_deref())
                            value=(point("start"))
                            autofocus=(autofocus)
                            class="input input-sm w-full min-w-0"
                        >
                    </label>
                    <label class="grid min-w-0 gap-1 text-xs text-base-content/60">
                        (t(cx, "End (optional)"))
                        <input
                            type=(date_type)
                            name=(&name)
                            aria-label=(t(cx, "{name}, end").replace(
                                "{name}",
                                &property.name,
                            ))
                            value=(point("end"))
                            class="input input-sm w-full min-w-0"
                        >
                    </label>
                </span>
            }
            PropertyKind::Relation(_) | PropertyKind::Reference(_) => {
                // A filter box for a script, then the target's rows (or, for a reference, the
                // app's things it offers): tick to link. With a limit of one, a radio list with
                // "None". `data-picker` keeps the filter to this list when a form holds several.
                <span
                    data-picker=""
                    data-search=(search)
                    data-name=(&name)
                    data-one=(one.then_some(""))
                    role="group"
                    aria-label=(&property.name)
                    class="grid"
                >
                    <input
                        type="search"
                        data-filter=""
                        autofocus=(autofocus)
                        placeholder=(if is_reference {
                            t(cx, "Find")
                        } else {
                            t(cx, "Find a row")
                        })
                        aria-label=(if is_reference {
                            t(cx, "Find")
                        } else {
                            t(cx, "Find a row")
                        })
                        class="input input-sm hidden w-full [[data-js]_&]:flex"
                    >
                    <span class="grid max-h-64 overflow-y-auto py-1">
                        if one {
                            <label
                                class="flex cursor-pointer items-center gap-2 rounded-field px-2 py-1 text-sm text-base-content/60 hover:bg-base-200"
                            >
                                <input
                                    type="radio"
                                    name=(&name)
                                    value=""
                                    checked=(value.is_none())
                                    class="radio radio-xs"
                                >
                                (t(cx, "None"))
                            </label>
                        }
                        for (row, title) in options {
                            <label
                                data-option=""
                                class="flex cursor-pointer items-center gap-2 rounded-field px-2 py-1 text-sm hover:bg-base-200 has-[:focus-visible]:bg-base-200"
                            >
                                if one {
                                    <input
                                        type="radio"
                                        name=(&name)
                                        value=(row.to_string())
                                        checked=(chosen(&row.to_string()))
                                        class="radio radio-xs"
                                    >
                                } else {
                                    <input
                                        type="checkbox"
                                        name=(&name)
                                        value=(row.to_string())
                                        checked=(chosen(&row.to_string()))
                                        class="checkbox checkbox-xs"
                                    >
                                }
                                if title.is_empty() {
                                    <span class="text-base-content/50">
                                        (t(cx, "Untitled"))
                                    </span>
                                } else {
                                    <span class="truncate">(title)</span>
                                }
                            </label>
                        }
                        if options.is_empty() {
                            <span
                                data-picker-empty=""
                                class="px-2 py-1 text-sm text-base-content/60"
                            >
                                (if is_reference {
                                    t(cx, "Nothing to pick yet.")
                                } else {
                                    t(cx, "That database has no rows yet.")
                                })
                            </span>
                        }
                    </span>
                </span>
            }
            PropertyKind::Checkbox => {
                <input
                    type="checkbox"
                    name=(&name)
                    aria-label=(&property.name)
                    value="on"
                    aria-invalid=(flagged)
                    aria-describedby=(note.as_deref())
                    checked=(value == Some(&Value::Bool(true)))
                    class="checkbox checkbox-sm"
                >
            }
            _ => {

            }
        }
        if let (Some(raw), Some(note)) = (invalid, &note) {
            <p
                id=(note)
                class="px-2 pb-2 text-xs text-warning [overflow-wrap:anywhere]"
            >
                (t(
                    cx,
                    "Stored value is not valid: {value}. Change it or clear it to fix it.",
                ).replace("{value}", &raw_text(raw)))
            </p>
        }
    }
    .boxed())
}
