//! `[[links]]` in page and row bodies (`oxidt_notes_core::page_links`): what can be linked to
//! (only what is not in the trash), where a link opens, what links to a page or row ("Linked
//! from"), and the two routes `db_script` answers the editor's link hooks with.
//!
//! - `GET /links?q=`: `{"items": [{"id", "title", "kind", "place"}]}`, the pages, databases
//!   and rows whose title contains `q`, for `[[` completion;
//! - `GET /links/resolve?targets=["…"]&from=`: each target (a JSON array, at most 200) as
//!   seen from the page or row `from`: `{"<target>": {"title", "href"}}`, or `null` when it
//!   resolves to nothing.

use oxidt_notes_core::{
    Id,
    page_links::{LinkKind, Linkable, resolve, scan, suggestions},
};
use serde_json::{Value, json};
use topcoat::{
    Result,
    context::Cx,
    router::{
        content::Json,
        query_params,
        response::{IntoResponse, Response},
        route,
    },
};

use crate::components::notes_text::t;

use crate::pool;

/// What the demo's references can point at, as `(target, label)`: its pages.
// Labels: English keys, translated where they are shown (`notes_text::t`).
pub const REFERENCES: [(&str, &str); 1] = [("page", "Page")];

pub use oxidt_notes_postgres::page_links::{linkables, linked_from, page_choices};

/// Where a link to `item` opens.
pub fn href(item: &Linkable) -> String {
    match (item.kind, item.parent) {
        (LinkKind::Page, _) => format!("/p/{}", item.id),
        (LinkKind::Database, _) => format!("/db/{}", item.id),
        (LinkKind::Row, Some(database)) => format!("/db/{database}?row={}", item.id),
        (LinkKind::Row, None) => format!("/db/?row={}", item.id),
    }
}

/// Each link in `body` (of the page or row `from`) that resolves, for an agent: the text as
/// written, the target's id, kind and current title.
pub fn resolved(body: &str, from: Id, all: &[Linkable]) -> Vec<Value> {
    scan(body)
        .iter()
        .filter_map(|link| {
            resolve(link.target, Some(from), all).map(|target| {
                json!({
                    "written": &body[link.range.clone()],
                    "id": target.id,
                    "kind": target.kind.as_str(),
                    "title": target.title,
                })
            })
        })
        .collect()
}

/// Where an item sits, for a suggestion: a row's database, or nothing.
fn place(cx: &Cx, item: &Linkable, all: &[Linkable]) -> String {
    match item.kind {
        LinkKind::Row => item
            .parent
            .and_then(|db| all.iter().find(|i| i.id == db))
            .map(|db| t(cx, "Row in {database}").replace("{database}", &db.title))
            .unwrap_or_default(),
        LinkKind::Database => t(cx, "Database"),
        LinkKind::Page => String::new(),
    }
}

#[query_params(error = bad_request)]
struct SuggestQuery {
    q: Option<String>,
}

#[route(GET "/links")]
pub async fn suggest(cx: &Cx) -> Result<Response> {
    let query = query_params::<SuggestQuery>(cx)?;
    let all = linkables(pool()).await?;
    let items: Vec<Value> = suggestions(query.q.as_deref().unwrap_or(""), &all, 8)
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "title": item.title,
                "kind": item.kind.as_str(),
                "place": place(cx, item, &all),
            })
        })
        .collect();
    Json(json!({ "items": items })).into_response(cx)
}

#[query_params(error = bad_request)]
struct ResolveQuery {
    from: Option<Id>,
    targets: String,
}

#[route(GET "/links/resolve")]
pub async fn resolve_targets(cx: &Cx) -> Result<Response> {
    let query = query_params::<ResolveQuery>(cx)?;
    let targets: Vec<String> = serde_json::from_str(&query.targets).unwrap_or_default();
    let all = linkables(pool()).await?;
    let answer: serde_json::Map<String, Value> = targets
        .into_iter()
        .take(200)
        .map(|target| {
            let found = resolve(&target, query.from, &all).map_or(
                Value::Null,
                |item| json!({ "title": item.title, "href": href(item) }),
            );
            (target, found)
        })
        .collect();
    Json(Value::Object(answer)).into_response(cx)
}

/// "Linked from": the pages and rows whose body links here. Quiet, and nothing at all when
/// none do.
#[topcoat::view::component]
pub async fn linked_from_list(
    cx: &Cx,
    items: &[Linkable],
    all: &[Linkable],
) -> Result<impl topcoat::view::View> {
    Ok(topcoat::view::view! {
        if !items.is_empty() {
            <section aria-label=(t(cx, "Linked from")) class="grid gap-1 text-sm">
                <p class="text-base-content/60">(t(cx, "Linked from"))</p>
                <ul class="grid gap-px">
                    for item in items {
                        let place = place(cx, item, all);
                        <li>
                            <a
                                href=(href(item))
                                class="flex items-baseline gap-2 rounded-field px-2 py-1 hover:bg-base-200"
                            >
                                <span class="truncate">
                                    (if item.title.trim().is_empty() {
                                        t(cx, "Untitled")
                                    } else {
                                        item.title.clone()
                                    })
                                </span>
                                if !place.is_empty() {
                                    <span class="shrink-0 text-xs text-base-content/55">
                                        (place)
                                    </span>
                                }
                            </a>
                        </li>
                    }
                </ul>
            </section>
        }
    })
}

/// Without script the body is a plain textarea showing `[[id]]`: list where its links go,
/// by their targets' current titles. With script the editor shows them in place.
#[topcoat::view::component]
pub async fn links_without_script(
    cx: &Cx,
    body: &str,
    from: Id,
    all: &[Linkable],
) -> Result<impl topcoat::view::View> {
    let mut targets: Vec<&Linkable> = Vec::new();
    for link in scan(body) {
        if let Some(target) = resolve(link.target, Some(from), all)
            && !targets.iter().any(|t| t.id == target.id)
        {
            targets.push(target);
        }
    }
    Ok(topcoat::view::view! {
        if !targets.is_empty() {
            <noscript>
                <section
                    aria-label=(t(cx, "Links in this text"))
                    class="grid gap-1 text-sm"
                >
                    <p class="text-base-content/60">(t(cx, "Links in this text"))</p>
                    <ul class="grid gap-px">
                        for item in &targets {
                            <li>
                                <a
                                    href=(href(item))
                                    class="block rounded-field px-2 py-1 hover:bg-base-200"
                                >
                                    (if item.title.trim().is_empty() {
                                        t(cx, "Untitled")
                                    } else {
                                        item.title.clone()
                                    })
                                </a>
                            </li>
                        }
                    </ul>
                </section>
            </noscript>
        }
    })
}
