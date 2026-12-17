//! A small Notion-like app on oxidt-notes: a sidebar tree of pages and databases, pages you
//! write in directly, and databases edited in a grid.
//! Every write is validated by oxidt-notes-core; `store` is plain SQL. Pages are
//! server-rendered and every change is a form POST, so the app works without script.
//! The registry's `db_script` saves as you type and edits cells without a reload;
//! `assets/notes.js` only styles the Markdown editor, which brings its own script.

use std::sync::OnceLock;

use oxidt_notes_core::Id;
use sqlx::PgPool;
use topcoat::{
    Result,
    asset::{Asset, AssetBundle, RouterBuilderAssetExt, asset},
    context::Cx,
    font::{Font, RouterBuilderFontExt, fontsource::fontsource_font},
    icon::icon,
    router::{Router, page, query_params},
    view::{Child, View, component, view},
};

use oxidt_notes_postgres::{actor, edits, links, store};

use crate::components::notes_text::t;

mod actions;
mod agent;
mod body;
mod history;
mod i18n;
mod page_tools;
mod pages;
mod read;
mod report;
mod table;
#[cfg(test)]
mod tests;
mod trash;
mod wiki;

// The registry's components, compiled from their sources as an app would have them after
// `topcoat ui add db_grid db_board db_list db_toolbar page_tree page_header --registry oxidt-notes`.
#[allow(dead_code)]
#[path = "../../../src/components"]
mod components {
    pub mod db_add_property;
    pub mod db_board;
    pub mod db_cell;
    pub mod db_field;
    pub mod db_grid;
    pub mod db_list;
    pub mod db_menu;
    pub mod db_properties;
    pub mod db_property_edit;
    pub mod db_row;
    pub mod db_script;
    pub mod db_toolbar;
    pub mod db_types;
    pub mod db_views;
    pub mod db_webmcp;
    // The demo's edited copy, as an app's would be (see the README, "Translation").
    #[path = "../../examples/demo/src/notes_text.rs"]
    pub mod notes_text;
    pub mod notice;
    pub mod page_header;
    pub mod page_tree;
    pub mod trash_list;
    pub mod version_history;
}

use components::db_script::db_script;
use components::notice::notice;
use components::page_tree::{TreeLinks, page_tree};

const CSS: Asset = topcoat::tailwind::stylesheet!();
/// Saves as you type and edits cells in place; everything works without it.
const SCRIPT: Asset = asset!("../assets/notes.js");
/// oxidt-ui's families: Geist for text, Newsreader for headings.
const GEIST: Font = fontsource_font!(
    GEIST,
    weight: [400, 500, 600],
    style: Normal,
    subset: Latin,
);
const NEWSREADER: Font = fontsource_font!(
    NEWSREADER,
    weight: [400, 500],
    style: [Normal, Italic],
    subset: Latin,
);

static POOL: OnceLock<PgPool> = OnceLock::new();

pub fn pool() -> &'static PgPool {
    POOL.get()
        .expect("the pool is set before the server starts")
}

#[tokio::main]
async fn main() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is set (see .env.example)");
    let pool = PgPool::connect(&url).await.expect("Postgres is reachable");
    oxidt_notes_postgres::MIGRATOR
        .run(&pool)
        .await
        .expect("migrations apply");
    POOL.set(pool).expect("the pool is set once");

    let app = app(AssetBundle::load().unwrap());
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_owned());
    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".to_owned());
    let listener = tokio::net::TcpListener::bind(format!("{host}:{port}"))
        .await
        .expect("the port is free");
    axum::serve(listener, app).await.unwrap();
}

fn app(assets: AssetBundle) -> axum::Router {
    let router = Router::builder()
        .page(home)
        .page(table::database_page)
        .page(pages::page_screen)
        .route(pages::create_page)
        .route(pages::change_page)
        .route(pages::save_body)
        .route(pages::move_page)
        .route(pages::delete_page)
        .route(history::restore_page)
        .route(history::restore_row)
        .page(trash::trash_page)
        .route(trash::restore)
        .route(trash::purge)
        .route(page_tools::page_tool_call)
        .route(wiki::suggest)
        .route(wiki::resolve_targets)
        .route(actions::create_database)
        .route(actions::change_database)
        .route(actions::move_database)
        .route(actions::delete_database)
        .route(actions::add_property)
        .route(actions::property_options)
        .route(actions::change_property)
        .route(actions::preview_formula)
        .route(actions::add_row)
        .route(actions::set_cell)
        .route(actions::change_row)
        .route(actions::save_row_body)
        .route(actions::add_view)
        .route(actions::change_view)
        .route(actions::set_sort)
        .route(actions::set_width)
        .route(actions::add_filter)
        .route(actions::remove_filter)
        .route(actions::clear_filter)
        .font(GEIST)
        .font(NEWSREADER)
        .assets(assets)
        .build();
    // Agent access at `/mcp` (unauthenticated: the demo has no accounts, see `agent`); the
    // Topcoat pages answer everything else.
    axum::Router::new()
        .nest("/mcp", agent::router())
        .route("/locale/{locale}", axum::routing::get(i18n::switch))
        .fallback_service(topcoat::router::tower::TowerService::new(router))
}

const LINKS: TreeLinks<'static> = TreeLinks {
    page_href: "/p/",
    database_href: "/db/",
    new_page: "/pages",
    new_database: "/databases",
};

/// The frame of every screen: the sidebar tree (a drawer on phones) and the content. A page
/// reads in one column of comfortable width; a database (`wide`) uses the full width. A
/// refused input's message shows at the top, and `db_script` reports saves in `#save-status`
/// at the top right, beside a screen's "…" menu.
#[component]
pub async fn document(
    cx: &Cx,
    title: &str,
    current: Option<Id>,
    error: Option<&str>,
    #[default] wide: bool,
    #[default] notice: Option<&str>,
    /// The trash page: its sidebar link shows as current.
    #[default]
    trash_current: bool,
    child: Child<'_>,
) -> Result<impl View> {
    let nodes = store::tree(pool()).await?;
    // A move to the trash comes back with `undo` (see `actions::trashed_at`).
    let undo = query_params::<UndoQuery>(cx)
        .ok()
        .and_then(|query| query.undo)
        .filter(|_| notice.is_some());
    let undo_action = undo.map(|id| format!("/trash/{id}/restore"));
    let column = if wide {
        "mx-auto grid w-full max-w-7xl grid-cols-[minmax(0,1fr)] content-start gap-8 px-4 pt-6 pb-24 sm:px-10 lg:pt-16"
    } else {
        "mx-auto grid w-full max-w-3xl grid-cols-[minmax(0,1fr)] content-start gap-8 px-4 pt-6 pb-24 sm:px-10 lg:pt-16"
    };
    Ok(view! {
        <!DOCTYPE html>
        <html lang=(if crate::i18n::german(cx) { "de" } else { "en" })>
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <title>
                    (title)
                    " · oxidt-notes"
                </title>
                // No favicon file: an empty one keeps the browser from asking for it.
                <link rel="icon" href="data:,">
                topcoat::font::link(font: GEIST)
                topcoat::font::link(font: NEWSREADER)
                <link rel="stylesheet" href=(CSS)>
                <script src=(SCRIPT) defer=(true)></script>
                topcoat::dev::script()
            </head>
            <body class="min-h-screen bg-base-100 text-base-content antialiased">
                <div class="drawer lg:drawer-open">
                    <input
                        id="sidebar"
                        type="checkbox"
                        aria-label=(t(cx, "Show the sidebar"))
                        class="drawer-toggle"
                    >
                    <div class="drawer-content relative min-h-screen min-w-0">
                        <p
                            id="save-status"
                            role="status"
                            class="save-status absolute end-14 top-3.5 text-xs text-base-content/60"
                        ></p>
                        <header class="flex h-12 items-center px-4 lg:hidden">
                            <label
                                for="sidebar"
                                aria-label=(t(cx, "Open the sidebar"))
                                class="btn btn-ghost btn-sm btn-square"
                            >
                                icon(data: oxidt_icons::MENU)
                            </label>
                        </header>
                        <main class=(column)>
                            if let Some(error) = error {
                                <div
                                    role="alert"
                                    class="alert alert-error alert-soft text-sm"
                                >
                                    (crate::i18n::say(cx, error))
                                </div>
                            }
                            // Not a mistake (a value changed underneath): said, not alarmed.
                            if let Some(message) = notice {
                                let message = crate::i18n::say(cx, message);
                                notice(message: &message, undo: undo_action.as_deref())
                            }
                            (child)
                        </main>
                    </div>
                    <div class="drawer-side z-20">
                        <label
                            for="sidebar"
                            aria-label=(t(cx, "Close the sidebar"))
                            class="drawer-overlay bg-black/40"
                        ></label>
                        // The tree scrolls on its own, so Trash stays in view at the bottom
                        // however long the tree or short the window.
                        <aside
                            class="flex h-dvh w-64 flex-col gap-6 border-e border-base-300 bg-base-200 px-3 pt-4 pb-3"
                        >
                            <a href="/" class="px-2 text-sm font-semibold">
                                "oxidt-notes"
                            </a>
                            <div class="-mx-1 min-h-0 flex-1 overflow-y-auto px-1">
                                page_tree(
                                    nodes: &nodes,
                                    current: current,
                                    links: &LINKS,
                                    trash: true
                                )
                            </div>
                            <a
                                href="/trash"
                                aria-current=(trash_current.then_some("page"))
                                class="flex items-center gap-2 rounded-field px-2 py-1.5 text-sm text-base-content/60 hover:bg-base-300 hover:text-base-content aria-[current=page]:bg-base-300/70 aria-[current=page]:text-base-content"
                            >
                                icon(data: oxidt_icons::TRASH)
                                (t(cx, "Trash"))
                            </a>
                            // The language switch: a cookie, as Cadence reads it.
                            <nav
                                aria-label=(t(cx, "Language"))
                                class="flex gap-1 px-2 text-xs text-base-content/60"
                            >
                                for (code, name) in [("en", "English"), ("de", "Deutsch")] {
                                    <a
                                        href=(format!("/locale/{code}"))
                                        lang=(code)
                                        aria-current=(((code == "de") == crate::i18n::german(cx)).then_some(
                                            "true",
                                        ))
                                        class="rounded-field px-1.5 py-0.5 hover:bg-base-300 hover:text-base-content aria-[current=true]:font-medium aria-[current=true]:text-base-content"
                                    >
                                        (name)
                                    </a>
                                }
                            </nav>
                        </aside>
                    </div>
                </div>
                // The registry's in-place editing for the database components.
                db_script()
            </body>
        </html>
    })
}

#[query_params(error = bad_request)]
struct UndoQuery {
    undo: Option<Id>,
}

#[query_params(error = bad_request)]
struct HomeQuery {
    error: Option<String>,
    notice: Option<String>,
}

#[page("/")]
async fn home(cx: &Cx) -> Result<impl View> {
    let query = query_params::<HomeQuery>(cx)?;
    let empty = store::tree(pool()).await?.is_empty();
    let home_title = t(cx, "Home");
    Ok(view! {
        document(
            title: &home_title,
            current: None,
            error: query.error.as_deref(),
            notice: query.notice.as_deref(),
            <h1 class="font-serif text-4xl font-medium">"oxidt-notes"</h1>
            <p class="text-base-content/70">
                if empty {
                    (t(cx, "Nothing here yet. Start with a page or a database."))
                } else {
                    (t(cx, "Pick a page or a database on the left, or start a new one."))
                }
            </p>
            <div class="flex flex-wrap gap-2">
                <form method="post" action="/pages">
                    <button type="submit" class="btn btn-primary btn-sm">
                        icon(data: oxidt_icons::PAGE)
                        (t(cx, "New page"))
                    </button>
                </form>
                <form method="post" action="/databases">
                    <button type="submit" class="btn btn-sm">
                        icon(data: oxidt_icons::DATABASE)
                        (t(cx, "New database"))
                    </button>
                </form>
            </div>
        )
    })
}
