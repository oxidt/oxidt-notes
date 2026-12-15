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
    page_links::{LinkKind, Linkable, resolve, scan, suggestions, targets},
};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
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
use crate::store;

/// What the demo's references can point at, as `(target, label)`: its pages.
// Labels: English keys, translated where they are shown (`notes_text::t`).
pub const REFERENCES: [(&str, &str); 1] = [("page", "Page")];

/// Every page, database and row outside the trash, as link targets.
pub async fn linkables(pool: &PgPool) -> store::Result<Vec<Linkable>> {
    let rows = sqlx::query(
        "SELECT id, 'page' AS kind, title, parent_id, created_at FROM pages \
         WHERE deleted_at IS NULL \
         UNION ALL \
         SELECT id, 'database', name, parent_id, created_at FROM databases \
         WHERE deleted_at IS NULL \
         UNION ALL \
         SELECT id, 'row', title, database_id, created_at FROM active_rows",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| Linkable {
            id: row.get("id"),
            kind: match row.get::<&str, _>("kind") {
                "page" => LinkKind::Page,
                "database" => LinkKind::Database,
                _ => LinkKind::Row,
            },
            title: row.get("title"),
            parent: row.get("parent_id"),
            created_at: row.get("created_at"),
        })
        .collect())
}

/// The pages with these ids that are not in the trash, as `(id, title)`.
pub async fn pages_by_ids(pool: &PgPool, ids: &[Id]) -> store::Result<Vec<(Id, String)>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query("SELECT id, title FROM pages WHERE deleted_at IS NULL AND id = ANY($1)")
        .bind(ids)
        .fetch_all(pool)
        .await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("id"), row.get("title")))
        .collect())
}

/// A first page of the pages whose title contains `query` (those starting with it first): a
/// page reference's picker.
pub async fn page_choices(
    pool: &PgPool,
    query: &str,
    limit: i64,
) -> store::Result<Vec<(Id, String)>> {
    let escaped = query
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let rows = sqlx::query(
        "SELECT id, title FROM pages WHERE deleted_at IS NULL AND title ILIKE $1 \
         ORDER BY (title ILIKE $2) DESC, lower(title), id LIMIT $3",
    )
    .bind(format!("%{escaped}%"))
    .bind(format!("{escaped}%"))
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| (row.get("id"), row.get("title")))
        .collect())
}

/// Where a link to `item` opens.
pub fn href(item: &Linkable) -> String {
    match (item.kind, item.parent) {
        (LinkKind::Page, _) => format!("/p/{}", item.id),
        (LinkKind::Database, _) => format!("/db/{}", item.id),
        (LinkKind::Row, Some(database)) => format!("/db/{database}?row={}", item.id),
        (LinkKind::Row, None) => format!("/db/?row={}", item.id),
    }
}

/// The pages and rows whose body links to `id`, oldest first. Bodies are scanned on each read;
/// nothing is stored, so a rename, a trash or a restore shows at once.
pub async fn linked_from(pool: &PgPool, all: &[Linkable], id: Id) -> store::Result<Vec<Linkable>> {
    let rows = sqlx::query(
        "SELECT id, body FROM pages WHERE deleted_at IS NULL AND body LIKE '%[[%' \
         UNION ALL SELECT id, body FROM active_rows WHERE body LIKE '%[[%'",
    )
    .fetch_all(pool)
    .await?;
    let mut from: Vec<Linkable> = rows
        .iter()
        .filter(|row| row.get::<Id, _>("id") != id)
        .filter(|row| targets(row.get("body"), Some(row.get("id")), all).contains(&id))
        .filter_map(|row| {
            all.iter()
                .find(|item| item.id == row.get::<Id, _>("id"))
                .cloned()
        })
        .collect();
    from.sort_by_key(|item| (item.created_at, item.id));
    Ok(from)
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
