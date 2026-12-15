//! A notice at the top of a screen: something happened that is no one's mistake ("Moved
//! “Plan” to the trash."), said, not alarmed, with an Undo button when the app offers one.
//!
//! `undo` is the address Undo posts to (for a move to the trash, the restore route of that
//! batch). `db_script` drops `notice=` and `undo=` from the address once shown, so a reload
//! is clean.

use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::notes_text::t;

#[component]
pub async fn notice(cx: &Cx, message: &str, #[default] undo: Option<&str>) -> Result<impl View> {
    Ok(view! {
        <div
            role="status"
            class="alert alert-soft flex items-center justify-between gap-2 py-2 text-sm"
        >
            <span>(message)</span>
            if let Some(undo) = undo {
                <form method="post" action=(undo)>
                    <button type="submit" class="btn btn-ghost btn-sm">
                        icon(data: oxidt_icons::RESTORE)
                        (t(cx, "Undo"))
                    </button>
                </form>
            }
        </div>
    }
    .boxed())
}
