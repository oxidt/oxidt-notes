//! The trash: what was deleted, by what was deleted itself (a page lists once, with what
//! went with it), each restorable as one batch or deleted for good after a confirmation.
//! Nothing empties it on a schedule.

use oxidt_notes_core::Id;
use topcoat::{
    Result,
    context::Cx,
    router::{error::SeeOther, page, path_param, query_params, route},
    view::{View, view},
};

use crate::components::notes_text::{t, t_date};

use crate::actions::{noticed_at, refused_at};
use crate::components::trash_list::{TrashItem, TrashKind, trash_list};
use crate::history::when;
use crate::store::{self, Restored};
use crate::{document, pool};

path_param!(item_id: Id else not_found);

#[query_params(error = bad_request)]
struct Query {
    error: Option<String>,
    notice: Option<String>,
}

#[page("/trash")]
pub async fn trash_page(cx: &Cx) -> Result<impl View> {
    let query = query_params::<Query>(cx)?;
    let items: Vec<TrashItem> = store::trash_list(pool())
        .await?
        .into_iter()
        .map(|entry| TrashItem {
            id: entry.id,
            kind: match entry.kind {
                "page" => TrashKind::Page,
                "database" => TrashKind::Database,
                _ => TrashKind::Row,
            },
            title: entry.title,
            deleted: t_date(cx, &when(entry.deleted_at)),
            inside: usize::try_from(entry.inside).unwrap_or(0),
            database: entry.database.map(|(_, name)| name),
        })
        .collect();
    let trash_title = t(cx, "Trash");
    Ok(view! {
        document(
            title: &trash_title,
            current: None,
            error: query.error.as_deref(),
            notice: query.notice.as_deref(),
            trash_current: true,
            <h1 class="font-serif text-4xl font-medium">(t(cx, "Trash"))</h1>
            trash_list(id: "trash", base: "/trash", items: &items)
        )
    })
}

/// Restores a batch and shows what came back.
#[route(POST "/trash/{item_id}/restore")]
pub async fn restore(cx: &Cx) -> Result<SeeOther> {
    let id = *item_id(cx)?;
    // Where it lives, read before the restore (the trash list knows a row's database).
    let entry = store::trash_list(pool())
        .await?
        .into_iter()
        .find(|t| t.id == id);
    let Some(entry) = entry else {
        return Ok(noticed_at("/trash", "That is no longer in the trash."));
    };
    let at = match (&entry.database, entry.kind) {
        (Some((db, _)), _) => format!("/db/{db}?row={id}"),
        (None, "database") => format!("/db/{id}"),
        (None, _) => format!("/p/{id}"),
    };
    Ok(match store::restore_trash(pool(), id).await? {
        Restored::Back { top_level: false } => noticed_at(&at, "Restored."),
        Restored::Back { top_level: true } => noticed_at(
            &at,
            "Restored at the top level: the page it was in is gone or in the trash.",
        ),
        Restored::Blocked(why) => refused_at("/trash", &why),
        Restored::Missing => noticed_at("/trash", "That is no longer in the trash."),
    })
}

/// Deletes a batch for good.
#[route(POST "/trash/{item_id}/purge")]
pub async fn purge(cx: &Cx) -> Result<SeeOther> {
    let id = *item_id(cx)?;
    Ok(if store::purge_trash(pool(), id).await? {
        noticed_at("/trash", "Deleted for good.")
    } else {
        noticed_at("/trash", "That is no longer in the trash.")
    })
}
