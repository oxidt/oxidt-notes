use oxidt_notes_core::{DatabaseView, Property, PropertyKind, view_properties};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::db_menu::{db_menu, property_search};
use super::db_property_edit::{EditContext, delete_confirm};
use super::db_types::type_icon;
use super::notes_text::{t, t_core};

/// The Properties picker of a view: a checkbox per property, ticked when the view shows it (a
/// table's columns, a board's or list's card properties). The title always shows, so it is
/// not listed.
///
/// The form posts to `action` with `action=properties` and one `shown` field per ticked
/// property id; pass each property's presence to `ViewConfig::set_shown`. It is marked
/// `data-pick` for a script that submits on each tick (the checkboxes join it through their
/// `form` attribute); without one a Save button shows. `id` names the list for its label.
///
/// With `edit`, each property has a "…" menu, shown on hover or focus: "Edit property" links
/// to `{base}?view={view}&edit={property}` for a page that opens `db_property_edit`, and
/// "Delete property" asks first, naming what goes.
#[component]
pub async fn db_properties(
    cx: &Cx,
    id: &str,
    action: &str,
    view: &DatabaseView,
    properties: &[Property],
    #[default] edit: Option<&EditContext>,
) -> Result<impl View> {
    let shown: Vec<_> = view_properties(properties, view)
        .into_iter()
        .map(|property| property.id)
        .collect();
    let label = format!("{id}-label");
    let form = format!("{id}-form");
    Ok(view! {
        <p id=(&label) class="sr-only">(t(cx, "Shown in this view"))</p>
        <ul
            data-picker=""
            aria-labelledby=(&label)
            class="grid max-h-80 grid-cols-1 content-start overflow-y-auto max-sm:has-[input[data-filter]]:min-h-80"
        >
            if properties.len() + edit.map_or(0, |e| e.unreadable.len()) > 6 {
                <li class="sticky top-0 z-10 bg-base-100">property_search()</li>
            }
            for property in properties.iter().filter(|p| p.kind != PropertyKind::Title) {
                let menu = format!("{id}-m-{}", property.id);
                <li
                    data-option=(&property.name)
                    class="group/prop flex items-center rounded-field hover:bg-base-200 has-[:focus-visible]:bg-base-200"
                >
                    <label
                        class="flex min-w-0 flex-1 cursor-pointer items-center gap-2 px-2 py-1.5 max-sm:min-h-11"
                    >
                        <span class="text-base-content/60">
                            icon(data: type_icon(property.kind.property_type()))
                        </span>
                        <span class="flex-1 truncate">(&property.name)</span>
                        if let Some(note) = edit.and_then(
                            |edit| edit.broken.get(&property.id),
                        ) {
                            <span
                                title=(t_core(cx, note))
                                class="shrink-0 text-warning"
                            >
                                icon(data: oxidt_icons::WARNING, label: note.as_str())
                            </span>
                        }
                        <input
                            type="checkbox"
                            name="shown"
                            form=(&form)
                            value=(property.id.to_string())
                            checked=(shown.contains(&property.id))
                            class="checkbox checkbox-sm"
                        >
                    </label>
                    if let Some(edit) = edit {
                        <button
                            type="button"
                            popovertarget=(&menu)
                            style=(format!("anchor-name: --{menu}"))
                            aria-label=(t(cx, "{name} options").replace(
                                "{name}",
                                &property.name,
                            ))
                            class="btn btn-ghost btn-xs btn-square max-sm:size-10 [@media(pointer:coarse)]:size-10 me-1 font-normal text-base-content/60 opacity-0 max-sm:opacity-100 group-hover/prop:opacity-100 group-focus-within/prop:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
                        >
                            icon(data: oxidt_icons::MORE)
                        </button>
                        db_menu(
                            id: &menu,
                            label: property.name.clone(),
                            class: "popover-end w-64",
                            if let Some(note) = edit.broken.get(&property.id) {
                                <p class="px-2 pb-1 text-xs text-base-content/60">
                                    (t_core(cx, note))
                                </p>
                            }
                            <a
                                href=(format!(
                                    "{}?view={}&edit={}",
                                    edit.base,
                                    edit.view,
                                    property.id,
                                ))
                                class="flex w-full items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 focus-visible:bg-base-200"
                            >
                                icon(data: oxidt_icons::EDIT)
                                (t(cx, "Edit property"))
                            </a>
                            <div class="my-1 border-t border-base-300"></div>
                            <details>
                                <summary
                                    class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 text-error hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                                >
                                    icon(data: oxidt_icons::TRASH)
                                    (t(cx, "Delete property"))
                                </summary>
                                delete_confirm(
                                    action: format!("{}/properties/{}", edit.base, property.id),
                                    question: edit.delete_question(
                                        &|text| t(cx, text),
                                        property,
                                    ),
                                    notes: edit.delete_notes(&|text| t(cx, text), property)
                                )
                            </details>
                        )
                    }
                </li>
            }
            // Properties that cannot be read: marked, with the reason and "Delete property".
            for property in edit.map_or(&[][..], |edit| edit.unreadable.as_slice()) {
                let menu = format!("{id}-m-{}", property.id);
                <li
                    data-option=(&property.name)
                    class="group/prop flex items-center rounded-field hover:bg-base-200 has-[:focus-visible]:bg-base-200"
                >
                    <span
                        class="flex min-w-0 flex-1 items-center gap-2 px-2 py-1.5 text-base-content/60"
                    >
                        <span class="flex-1 truncate">(&property.name)</span>
                        <span
                            title=(t_core(cx, &property.reason))
                            class="shrink-0 text-warning"
                        >
                            icon(
                                data: oxidt_icons::WARNING,
                                label: t_core(cx, &property.reason)
                            )
                        </span>
                    </span>
                    if let Some(edit) = edit {
                        <button
                            type="button"
                            popovertarget=(&menu)
                            style=(format!("anchor-name: --{menu}"))
                            aria-label=(t(cx, "{name} options").replace(
                                "{name}",
                                &property.name,
                            ))
                            class="btn btn-ghost btn-xs btn-square max-sm:size-10 [@media(pointer:coarse)]:size-10 me-1 font-normal text-base-content/60 opacity-0 max-sm:opacity-100 group-hover/prop:opacity-100 group-focus-within/prop:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
                        >
                            icon(data: oxidt_icons::MORE)
                        </button>
                        db_menu(
                            id: &menu,
                            label: property.name.clone(),
                            class: "popover-end w-64",
                            <p class="px-2 pb-1 text-xs text-base-content/60">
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
                                    action: format!("{}/properties/{}", edit.base, property.id),
                                    question: t(cx, "Delete {name} and its value in every row?").replace(
                                        "{name}",
                                        &property.name,
                                    ),
                                    notes: Vec::new()
                                )
                            </details>
                        )
                    }
                </li>
            }
        </ul>
        <form id=(&form) method="post" action=(action) data-pick="">
            <input type="hidden" name="action" value="properties">
            <button type="submit" class="btn btn-sm mt-1 w-full [[data-js]_&]:hidden">
                (t(cx, "Save"))
            </button>
        </form>
    }
    .boxed())
}
