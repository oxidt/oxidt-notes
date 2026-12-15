//! The page screen and its form POSTs. A page has a title, an icon, a Markdown body and a
//! parent; `oxidt_notes_core::tree` checks each change, and a refused one comes back as
//! `?error=` (or as JSON to `db_script`, which saves the title and body as you type). The body
//! is always an editor: there is no separate read view.

use oxidt_notes_core::{
    Id, page_links,
    tree::{self, NodeKind},
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    router::{
        content::Form,
        error::{RouterErrorExt, SeeOther, see_other},
        page, path_param, query_params,
        response::Response,
        route,
    },
    view::{View, view},
};

use crate::components::notes_text::t;

use crate::actions::{moved_words, one, parent_of, refused_at, saved, trashed_at};
use crate::body::body_form;
use crate::components::page_header::page_header;
use crate::{document, pool, store};

path_param!(page_id: Id else not_found);

type Fields = Form<Vec<(String, String)>>;

#[query_params(error = bad_request)]
struct Query {
    error: Option<String>,
    /// Something changed underneath (see `actions::noticed_at`).
    notice: Option<String>,
    /// The page's version history, and the version shown in it.
    history: Option<String>,
    version: Option<Id>,
}

fn back(id: Id) -> SeeOther {
    see_other(format!("/p/{id}"))
}

#[page("/p/{page_id}")]
pub async fn page_screen(cx: &Cx) -> Result<impl View> {
    let id = *page_id(cx)?;
    let query = query_params::<Query>(cx)?;
    let page = store::page(pool(), id).await?.ok_or_not_found()?;
    let nodes = store::tree(pool()).await?;
    let base = format!("/p/{id}");
    let title = shown_title(cx, &page.title);
    // The pages above, for the path at the top.
    let path: Vec<(String, String)> = tree::ancestors(&nodes, id)
        .into_iter()
        .filter_map(|at| nodes.iter().find(|node| node.id == at))
        .map(|node| (format!("/p/{}", node.id), shown_title(cx, &node.title)))
        .collect();
    let inside: Vec<(String, String, bool)> = tree::children(&nodes, Some(id))
        .map(|node| match node.kind {
            NodeKind::Page => (
                format!("/p/{}", node.id),
                shown_title(cx, &node.title),
                false,
            ),
            NodeKind::Database => (
                format!("/db/{}", node.id),
                shown_title(cx, &node.title),
                true,
            ),
        })
        .collect();
    let below = tree::descendants(&nodes, id).len();
    // Every other page, indented by level: where this one can move. Its own subpages stay
    // in the list; the core refuses them with a message.
    let targets: Vec<(String, String, bool)> = nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Page && node.id != id)
        .map(|node| {
            let indent = "\u{2002}".repeat(tree::depth(&nodes, node.id).saturating_sub(1));
            (
                node.id.to_string(),
                format!("{indent}{}", shown_title(cx, &node.title)),
                page.parent == Some(node.id),
            )
        })
        .collect();
    let delete_text = match below {
        0 => t(cx, "Move this page to the trash?"),
        1 => t(
            cx,
            "Move this page and the page or database inside it to the trash?",
        ),
        n => t(
            cx,
            "Move this page and the {n} pages and databases inside it to the trash?",
        )
        .replace("{n}", &n.to_string()),
    };
    let all = crate::wiki::linkables(pool()).await?;
    let backlinks = crate::wiki::linked_from(pool(), &all, id).await?;
    let history = match &query.history {
        Some(_) => {
            let versions = store::versions(pool(), id).await?;
            let selected = match query.version.or_else(|| versions.first().map(|v| v.id)) {
                Some(version) => store::version(pool(), id, version).await?,
                None => None,
            };
            let shown = selected.as_ref().map_or_else(String::new, |version| {
                page_links::shown(&version.body, Some(id), &all, crate::wiki::href)
            });
            Some((versions, selected, shown))
        }
        None => None,
    };
    let parent = id.to_string();
    let title_action = format!("{base}/title");
    let body_action = format!("{base}/body");
    // What the title and body editors show: a save is refused if they changed underneath.
    let tag =
        |text: &str| oxidt_notes_core::value_tag(Some(&serde_json::Value::String(text.to_owned())));
    let (title_base, body_base) = (tag(&page.title), tag(&page.body));

    // The page's agent tools for an agent in the browser (WebMCP).
    let scope = oxidt_notes_core::agent::PageScope::Page(id);
    let tools = crate::agent::page_tools(scope);
    let tools_endpoint = crate::page_tools::endpoint(scope);
    let page_text = t(cx, "Page text");
    Ok(view! {
        document(
            title: &title,
            current: Some(id),
            error: query.error.as_deref(),
            notice: query.notice.as_deref(),
            crate::components::db_webmcp::db_webmcp(
                endpoint: &tools_endpoint,
                tools: &tools
            )
            if !path.is_empty() {
                <nav
                    aria-label=(t(cx, "Path"))
                    class="-mb-4 flex min-w-0 flex-wrap items-center gap-1.5 text-sm text-base-content/60"
                >
                    for (at, (href, name)) in path.iter().enumerate() {
                        if at > 0 {
                            <span aria-hidden="true">"/"</span>
                        }
                        <a href=(href) class="truncate hover:text-base-content">
                            (name)
                        </a>
                    }
                </nav>
            }
            // Pinned to the top right, beside the save status.
            <button
                type="button"
                popovertarget="page-more"
                style="anchor-name: --page-more"
                aria-label=(t(cx, "More actions"))
                title=(t(cx, "More actions"))
                class="btn btn-ghost btn-sm btn-square absolute end-3 top-2 font-normal text-base-content/60"
            >
                icon(data: oxidt_icons::MORE)
            </button>
            <div
                id="page-more"
                popover="auto"
                style="position-anchor: --page-more"
                class="popover popover-end w-72 text-sm"
            >
                <form
                    method="post"
                    action=(format!("{base}/move"))
                    class="grid gap-2 p-1"
                >
                    <label class="grid gap-1 text-xs text-base-content/60">
                        (t(cx, "Move this page into"))
                        <select name="parent" class="select select-sm w-full">
                            <option value="" selected=(page.parent.is_none())>
                                (t(cx, "Top level"))
                            </option>
                            for (value, name, selected) in &targets {
                                <option value=(value) selected=(*selected)>(name)</option>
                            }
                        </select>
                    </label>
                    <button type="submit" class="btn btn-sm">
                        (t(cx, "Move page"))
                    </button>
                </form>
                <a
                    href=(format!("/p/{id}?history=1"))
                    class="mt-2 flex items-center gap-2 rounded-field border-t border-base-300 px-2 py-1.5 pt-2 hover:bg-base-200 focus-visible:bg-base-200"
                >
                    icon(data: oxidt_icons::HISTORY)
                    (t(cx, "Version history"))
                </a>
                // A page moves at once; one with pages or databases inside asks first.
                if below == 0 {
                    <form
                        method="post"
                        action=(format!("{base}/delete"))
                        class="mt-2 border-t border-base-300 pt-2"
                    >
                        <button
                            type="submit"
                            class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 text-start hover:bg-base-200"
                        >
                            icon(data: oxidt_icons::TRASH)
                            (t(cx, "Move to trash"))
                        </button>
                    </form>
                } else {
                    <details class="mt-2 border-t border-base-300 pt-2">
                        <summary
                            class="flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                        >
                            icon(data: oxidt_icons::TRASH)
                            (t(cx, "Move to trash"))
                        </summary>
                        <form
                            method="post"
                            action=(format!("{base}/delete"))
                            class="grid gap-2 px-2 pt-1"
                        >
                            <p>(&delete_text)</p>
                            <p class="text-xs text-base-content/60">
                                (t(cx, "You can restore it from the trash."))
                            </p>
                            <button type="submit" class="btn btn-sm">
                                (t(cx, "Move to trash"))
                            </button>
                        </form>
                    </details>
                }
            </div>
            page_header(
                id: "page",
                action: &title_action,
                title: &page.title,
                emoji: page.icon.as_deref(),
                base: Some(&title_base)
            )
            body_form(
                action: &body_action,
                value: &page.body,
                label: &page_text,
                base: Some(&body_base),
                links_from: Some(id)
            )
            crate::wiki::links_without_script(body: &page.body, from: id, all: &all)
            crate::wiki::linked_from_list(items: &backlinks, all: &all)
            if let Some((versions, selected, shown)) = &history {
                let close = format!("/p/{id}");
                let link = format!("{close}?history=1");
                let restore = format!("{close}/restore");
                crate::history::history_dialog(
                    close: &close,
                    link: &link,
                    restore: &restore,
                    versions: versions,
                    selected: selected.as_ref(),
                    properties: &[],
                    body: shown
                )
            }
            <section aria-label=(t(cx, "Inside this page")) class="grid gap-1">
                <div class="flex items-center gap-2 text-sm text-base-content/60">
                    (t(cx, "Inside this page"))
                    <button
                        type="button"
                        popovertarget="page-add"
                        style="anchor-name: --page-add"
                        aria-label=(t(cx, "Add a page or database inside"))
                        title=(t(cx, "Add a page or database inside"))
                        class="btn btn-ghost btn-xs btn-square font-normal"
                    >
                        icon(data: oxidt_icons::ADD)
                    </button>
                    <div
                        id="page-add"
                        popover="auto"
                        style="position-anchor: --page-add"
                        class="popover w-44 text-sm text-base-content"
                    >
                        <form method="post" action="/pages">
                            <input type="hidden" name="parent" value=(&parent)>
                            <button
                                type="submit"
                                class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200"
                            >
                                icon(data: oxidt_icons::PAGE)
                                (t(cx, "New page"))
                            </button>
                        </form>
                        <form method="post" action="/databases">
                            <input type="hidden" name="parent" value=(&parent)>
                            <button
                                type="submit"
                                class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200"
                            >
                                icon(data: oxidt_icons::DATABASE)
                                (t(cx, "New database"))
                            </button>
                        </form>
                    </div>
                </div>
                if !inside.is_empty() {
                    <ul class="grid">
                        for (href, name, is_database) in &inside {
                            <li>
                                <a
                                    href=(href)
                                    class="-mx-2 flex items-center gap-2 rounded-field px-2 py-1.5 text-sm hover:bg-base-200"
                                >
                                    <span class="text-base-content/60">
                                        if *is_database {
                                            icon(data: oxidt_icons::DATABASE)
                                        } else {
                                            icon(data: oxidt_icons::PAGE)
                                        }
                                    </span>
                                    (name)
                                </a>
                            </li>
                        }
                    </ul>
                }
            </section>
        )
    })
}

fn shown_title(cx: &Cx, title: &str) -> String {
    if title.is_empty() {
        t(cx, "Untitled")
    } else {
        title.to_owned()
    }
}

#[route(POST "/pages")]
pub async fn create_page(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let parent = parent_of(&fields);
    if let Err(error) = tree::check_parent(&store::tree(pool()).await?, parent) {
        return Ok(refused_at("/", &error.to_string()));
    }
    let id = store::create_page(pool(), parent).await?;
    Ok(back(id))
}

/// The title or the icon, from the header at the top of the page.
#[route(POST "/p/{page_id}/title")]
pub async fn change_page(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let id = *page_id(cx)?;
    let here = format!("/p/{id}");
    let has = |name: &str| fields.iter().any(|(key, _)| key == name);
    if has("title") {
        match tree::title(one(&fields, "title")) {
            Ok(title) => {
                let base = Some(one(&fields, "base")).filter(|base| !base.is_empty());
                let written = store::set_page_title(pool(), id, &title, base).await?;
                if !matches!(written, store::CellWrite::Saved { .. }) || !has("icon") {
                    return crate::actions::field_saved(cx, &here, written, |now| {
                        oxidt_notes_core::conflict::of_title(
                            now.as_ref().and_then(|v| v.as_str()).unwrap_or_default(),
                            &title,
                        )
                    });
                }
            }
            Err(error) => return saved(cx, &here, Err(error.to_string())),
        }
    }
    if has("icon") {
        match tree::icon(one(&fields, "icon")) {
            Ok(icon) => store::set_page_icon(pool(), id, icon.as_deref()).await?,
            Err(error) => return saved(cx, &here, Err(error.to_string())),
        }
    }
    saved(cx, &here, Ok(()))
}

#[route(POST "/p/{page_id}/body")]
pub async fn save_body(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let id = *page_id(cx)?;
    // Not `one`: it trims, and the body keeps its whitespace.
    let raw = fields
        .iter()
        .find(|(key, _)| key == "body")
        .map_or("", |(_, value)| value.as_str());
    let here = format!("/p/{id}");
    match tree::body(raw) {
        Ok(body) => {
            let base = Some(one(&fields, "base")).filter(|base| !base.is_empty());
            let written =
                store::set_page_body(pool(), id, &body, base, crate::actions::base_text(&fields))
                    .await?;
            crate::actions::field_saved(cx, &here, written, |now| {
                oxidt_notes_core::conflict::of_text(
                    now.as_ref().and_then(|v| v.as_str()).unwrap_or_default(),
                )
            })
        }
        Err(error) => saved(cx, &here, Err(error.to_string())),
    }
}

#[route(POST "/p/{page_id}/move")]
pub async fn move_page(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let id = *page_id(cx)?;
    let parent = parent_of(&fields);
    if let Err(error) = tree::check_move(&store::tree(pool()).await?, id, parent) {
        return Ok(refused_at(&format!("/p/{id}"), &error.to_string()));
    }
    store::move_page(pool(), id, parent).await?;
    Ok(back(id))
}

/// Moves the page and everything under it to the trash, then shows its parent.
#[route(POST "/p/{page_id}/delete")]
pub async fn delete_page(cx: &Cx) -> Result<SeeOther> {
    let id = *page_id(cx)?;
    let page = store::page(pool(), id).await?.ok_or_not_found()?;
    let inside = tree::descendants(&store::tree(pool()).await?, id).len();
    store::trash(pool(), id).await?;
    Ok(see_other(trashed_at(
        &page
            .parent
            .map_or_else(|| "/".to_owned(), |parent| format!("/p/{parent}")),
        id,
        &moved_words(&|text| t(cx, text), &page.title, inside, None),
    )))
}
