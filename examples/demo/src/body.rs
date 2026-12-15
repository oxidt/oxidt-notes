//! The Markdown body of a page or a row: always an editor, saved as you type
//! (`data-autosave`), with a Save button until the script has started.

use oxidt_markdown_editor::topcoat::markdown_editor;
use oxidt_notes_core::Id;
use topcoat::{
    Result,
    context::Cx,
    view::{View, attributes, component, view},
};

use crate::components::notes_text::t;

/// The body form, posting `body` to `action`; `label` names it for screen readers. With
/// `base` (the `value_tag` of `value`) it posts that too, and a save is refused if the body
/// changed underneath; `db_script` keeps it current after each save.
#[component]
pub async fn body_form(
    cx: &Cx,
    action: &str,
    value: &str,
    label: &str,
    #[default] base: Option<&str>,
    /// The page or row the body belongs to: turns on the editor's link hooks, which
    /// `db_script` answers through the `/links` routes: `[[` completes, a link shows its
    /// target's current title, Cmd/Ctrl+click opens it.
    #[default]
    links_from: Option<Id>,
) -> Result<impl View> {
    Ok(view! {
        <form
            method="post"
            action=(action)
            data-autosave=""
            data-page-links=(links_from.map(|_| "/links"))
            data-from=(links_from.map(|id| id.to_string()))
            class="page-body"
        >
            if let Some(base) = base {
                <input type="hidden" name="base" value=(base)>
            }
            markdown_editor(
                value: value,
                attrs: attributes! {
                    id="page-body"
                    name="body"
                    aria-label=(label)
                    placeholder=(t(cx, "Start writing"))
                    maxlength="100000"
                    data-wiki-links=(links_from.map(|_| ""))
                    data-completion-triggers=(links_from.map(|_| "[\"[[\"]"))
                    class="min-h-48 w-full resize-y bg-transparent leading-7 outline-none"
                }
            )
            <button
                type="submit"
                class="btn btn-primary btn-sm mt-3 [[data-js]_&]:hidden"
            >
                (t(cx, "Save text"))
            </button>
        </form>
    })
}
