use oxidt_notes_core::{Id, Property, PropertyType, RollupConfig, RollupFunction, rollups};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::db_menu::db_menu;
use super::db_types::{ADDABLE_TYPES, rollup_label, type_icon};
use super::notes_text::t;

/// A relation of this database and the properties of its target, for the rollup choices.
pub type RollupSource = (Property, Vec<Property>);

/// A "+" button that opens the add-property menu: a name, the types with their icons, and the
/// inputs the chosen type needs (options, number format, formula, the database a relation
/// links to, what a rollup calculates). No script: the menu is a native popover and the
/// type's inputs show through CSS `:has()`. A `[data-filter]` search box shows only under
/// `[data-js]`, for a script that filters the `[data-option]` types as you type.
///
/// The form is `data-json`, for a script that posts it as JSON and, when the value is
/// refused, keeps the menu open with what was typed and the reason in `[data-form-error]`.
///
/// `id` names the popover and must be unique on the page. The form posts to `action` with the
/// fields `name`, `type` (a `PropertyType` name), `options`, `format` and `expression` (pass
/// them to `oxidt_notes_core::property_config`, then `PropertyKind::parse`); for a relation
/// `database`, `limit` (`one`) and `two_way` (`on`); for a rollup the fields of
/// [`rollup_fields`]; for a reference `target` (one of `references`, `(target, label)`: the
/// things the app lets a reference point at; none offers no Reference type) and
/// `reference_limit` (`one`). With `formula_preview`, the formula field is `data-formula`: `db_script`
/// posts what is typed there (`expression`) and shows the answer, `{"type": …}` or
/// `{"error": …}`, under it.
///
/// `databases` are the ones a relation can link to (this one included). `sources` are this
/// database's relations with their targets' properties; the rollup choices offer, per target
/// property, only the functions that fit it (`rollups::fitting`).
///
/// ```ignore
/// view! { db_add_property(id: "tasks-add", action: "/db/tasks/properties", databases: &dbs, sources: &[]) }
/// ```
#[component]
pub async fn db_add_property(
    cx: &Cx,
    id: &str,
    action: &str,
    #[default] databases: &[(Id, String)],
    #[default] sources: &[RollupSource],
    #[default] formula_preview: Option<&str>,
    #[default] references: &[(String, String)],
) -> Result<impl View> {
    let reference_class = "hidden gap-2 text-xs text-base-content/55 group-has-[[name=type][value=reference]:checked]/add:grid";
    let relation_class = "hidden gap-2 text-xs text-base-content/55 group-has-[[name=type][value=relation]:checked]/add:grid";
    let rollup_class = "hidden gap-1 text-xs text-base-content/55 group-has-[[name=type][value=rollup]:checked]/add:grid";
    // Each input shows only while its type is ticked. The classes are literal so Tailwind
    // finds them; `[name=type]` keeps the format's own selected option from matching, and
    // `^=multi` stands for `multi_select`, as Tailwind reads an underscore as a space.
    let options_class = "hidden gap-1 text-xs text-base-content/55 group-has-[[name=type][value=select]:checked]/add:grid group-has-[[name=type][value^=multi]:checked]/add:grid";
    let format_class = "hidden gap-1 text-xs text-base-content/55 group-has-[[name=type][value=number]:checked]/add:grid";
    let expression_class = "hidden gap-1 text-xs text-base-content/55 group-has-[[name=type][value=formula]:checked]/add:grid";
    Ok(view! {
        <button
            type="button"
            popovertarget=(id)
            style=(format!("anchor-name: --{id}"))
            aria-label=(t(cx, "Add a property"))
            title=(t(cx, "Add a property"))
            class="flex h-9 w-full cursor-pointer items-center justify-center text-base-content/45 hover:text-base-content"
        >
            icon(data: oxidt_icons::ADD)
        </button>
        db_menu(
            id: id,
            label: t(cx, "Add a property"),
            class: "popover-end w-72",
            <form
                method="post"
                action=(action)
                data-json=""
                class="group/add grid gap-2"
            >
                <input
                    type="text"
                    name="name"
                    required=(true)
                    maxlength="200"
                    placeholder=(t(cx, "Property name"))
                    aria-label=(t(cx, "Property name"))
                    autofocus=(true)
                    class="input input-sm w-full"
                >
                // Shown under a script that filters the types as you type; without one the
                // whole list shows.
                <div data-picker="" class="grid gap-2">
                    <input
                        type="search"
                        data-filter=""
                        placeholder=(t(cx, "Find a type"))
                        aria-label=(t(cx, "Find a type"))
                        class="input input-sm hidden w-full [[data-js]_&]:flex"
                    >
                    <fieldset class="grid grid-cols-2 gap-x-1">
                        <legend class="px-2 pb-1 text-xs text-base-content/55">
                            (t(cx, "Type"))
                        </legend>
                        for (property_type, label) in ADDABLE_TYPES {
                            <label
                                data-option=""
                                class="flex cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 has-[:checked]:bg-base-200 has-[:checked]:font-medium has-[:focus-visible]:outline-2"
                            >
                                <input
                                    type="radio"
                                    name="type"
                                    value=(property_type.as_str())
                                    checked=(property_type == PropertyType::Text)
                                    class="sr-only"
                                >
                                <span class="text-base-content/55">
                                    icon(data: type_icon(property_type))
                                </span>
                                (t(cx, label))
                            </label>
                        }
                        // What the app lets a reference point at (its own things, such as
                        // issues); offered only when it names some.
                        if !references.is_empty() {
                            <label
                                data-option=""
                                class="flex cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 has-[:checked]:bg-base-200 has-[:checked]:font-medium has-[:focus-visible]:outline-2"
                            >
                                <input
                                    type="radio"
                                    name="type"
                                    value="reference"
                                    class="sr-only"
                                >
                                <span class="text-base-content/55">
                                    icon(data: type_icon(PropertyType::Reference))
                                </span>
                                (t(cx, "Reference"))
                            </label>
                        }
                    </fieldset>
                </div>
                <label class=(options_class)>
                    (t(cx, "Options, one per line"))
                    <textarea
                        name="options"
                        rows="3"
                        placeholder=(t(cx, "Low\nMedium\nHigh"))
                        class="textarea textarea-sm w-full"
                    ></textarea>
                </label>
                <label class=(format_class)>
                    (t(cx, "Format"))
                    <select name="format" class="select select-sm w-full">
                        <option value="number">(t(cx, "Number"))</option>
                        <option value="number_with_commas">
                            (t(cx, "Number with commas"))
                        </option>
                        <option value="percent">
                            (t(cx, "Percent (0.5 shows as 50%)"))
                        </option>
                        <option value="currency">(t(cx, "Euro"))</option>
                    </select>
                </label>
                <label class=(expression_class)>
                    (t(cx, "Formula"))
                    <input
                        type="text"
                        data-formula=(formula_preview.unwrap_or_default())
                        name="expression"
                        placeholder=(t(cx, "prop(\"Price\") * 2"))
                        class="input input-sm w-full font-mono"
                    >
                    <p data-formula-status="" aria-live="polite" class="min-h-4"></p>
                </label>
                <div class=(relation_class)>
                    <label class="grid gap-1">
                        (t(cx, "Links to rows of"))
                        <select name="database" class="select select-sm w-full">
                            for (database, name) in databases {
                                <option value=(database.to_string())>
                                    if name.is_empty() {
                                        (t(cx, "Untitled"))
                                    } else {
                                        (name)
                                    }
                                </option>
                            }
                        </select>
                    </label>
                    <label
                        class="flex cursor-pointer items-center gap-2 text-sm text-base-content"
                    >
                        <input
                            type="checkbox"
                            name="limit"
                            value="one"
                            class="checkbox checkbox-xs"
                        >
                        (t(cx, "Link one row at most"))
                    </label>
                    <label
                        class="flex cursor-pointer items-center gap-2 text-sm text-base-content"
                    >
                        <input
                            type="checkbox"
                            name="two_way"
                            value="on"
                            class="checkbox checkbox-xs"
                        >
                        (t(cx, "Also show on the other database"))
                    </label>
                </div>
                <div class=(rollup_class)>rollup_fields(sources: sources)</div>
                if !references.is_empty() {
                    <div class=(reference_class)>
                        <label class="grid gap-1">
                            (t(cx, "Points at"))
                            <select name="target" class="select select-sm w-full">
                                for (target, label) in references {
                                    <option value=(target)>(label)</option>
                                }
                            </select>
                        </label>
                        <label
                            class="flex cursor-pointer items-center gap-2 text-sm text-base-content"
                        >
                            <input
                                type="checkbox"
                                name="reference_limit"
                                value="one"
                                class="checkbox checkbox-xs"
                            >
                            (t(cx, "One at most"))
                        </label>
                    </div>
                }
                <p data-form-error="" role="alert" class="hidden text-xs text-error"></p>
                <button type="submit" class="btn btn-primary btn-sm">
                    (t(cx, "Add property"))
                </button>
            </form>
        )
    }
    .boxed())
}

/// A rollup's three fields, each narrowing the next with `db_script`: the relation
/// (`rollup_relation`), a property of its target (`rollup_property`; each option carries its
/// relation and the functions that fit it) and the calculation (`rollup_function`). Read them
/// with `rollups::from_parts` and check with `rollups::check`; without the script every
/// option shows and the check refuses what does not fit. `current` is the rollup being edited.
#[component]
pub async fn rollup_fields(
    cx: &Cx,
    sources: &[RollupSource],
    #[default] current: Option<&RollupConfig>,
) -> Result<impl View> {
    let relation = current.map(|c| c.relation_property_id);
    let target = current.map(|c| c.target_property_id);
    let function = current.map(|c| c.function);
    let targets: Vec<(&Property, &Property, String)> = sources
        .iter()
        .flat_map(|(relation, targets)| {
            targets.iter().map(move |target| {
                let fits = rollups::fitting(&target.kind)
                    .into_iter()
                    .map(RollupFunction::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                (relation, target, fits)
            })
        })
        .collect();
    let label = "grid gap-1 text-xs text-base-content/60";
    Ok(view! {
        if sources.is_empty() {
            <p>(t(cx, "A rollup reads a relation. Add a relation first."))</p>
        } else {
            <div data-rollup="" class="grid gap-2">
                <label class=(label)>
                    (t(cx, "Relation"))
                    <select name="rollup_relation" class="select select-sm w-full">
                        for (each, _) in sources {
                            <option
                                value=(each.id.to_string())
                                selected=(relation == Some(each.id))
                            >
                                (&each.name)
                            </option>
                        }
                    </select>
                </label>
                <label class=(label)>
                    (t(cx, "Property"))
                    <select name="rollup_property" class="select select-sm w-full">
                        for (each, property, fits) in &targets {
                            <option
                                value=(property.id.to_string())
                                data-relation=(each.id.to_string())
                                data-functions=(fits)
                                selected=(relation == Some(each.id)
                                    && target == Some(property.id))
                            >
                                (format!("{} → {}", each.name, property.name))
                            </option>
                        }
                    </select>
                </label>
                <label class=(label)>
                    (t(cx, "Calculate"))
                    <select name="rollup_function" class="select select-sm w-full">
                        for each in RollupFunction::ALL {
                            <option
                                value=(each.as_str())
                                selected=(function == Some(each))
                            >
                                (t(cx, rollup_label(each)))
                            </option>
                        }
                    </select>
                </label>
            </div>
        }
    }
    .boxed())
}
