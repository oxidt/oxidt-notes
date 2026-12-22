//! The database screen: the title, the view tabs and toolbar, and the current view (`?view=`,
//! the first by default) as a grid, a board or a list. `?row=` opens one row as a form
//! instead.

use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    Id, NumberFormats, PropertyKind, PropertyType, QueryContext, RowSearch, ViewType, board,
    edit::{self, Usage},
    formula, page_links, query_rows, relations, rollups, search_rows,
    tree::{self, NodeKind},
    value_tag, view_properties, with_kept,
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    router::{error::RouterErrorExt, page, query_params},
    view::{View, ViewExt, view},
};

use crate::actions::db_id;
use crate::body::body_form;
use crate::components::db_add_property::RollupSource;
use crate::components::db_board::db_board;
use crate::components::db_grid::{db_grid, lost_text};
use crate::components::db_list::db_list;
use crate::components::db_property_edit::{EditContext, db_property_edit, type_change_text};
use crate::components::db_row::db_row;
use crate::components::db_toolbar::db_toolbar;
use crate::components::db_webmcp::db_webmcp;
use crate::components::notes_text::{t, time_zone};
use crate::components::page_header::page_header;
use crate::{document, edits, pool, read, store};

#[query_params(error = bad_request)]
struct Query {
    /// A relation's or reference's picker searched without script: the property, and the text.
    find: Option<Id>,
    q: Option<String>,
    /// The view shown; the first one when missing or unknown.
    view: Option<Id>,
    /// Temporary search over this view's visible properties.
    search: Option<String>,
    /// Read-only chart of a numeric property shown in this view.
    chart: Option<Id>,
    /// The row open as a page.
    row: Option<Id>,
    /// A row being written that stays in the view even if its filter hides it (a new row,
    /// asked for by `db_script` while its title is typed).
    keep: Option<Id>,
    /// The property whose editor is open.
    edit: Option<Id>,
    /// A type change to confirm: the property, and the type (`to`).
    change: Option<Id>,
    to: Option<String>,
    error: Option<String>,
    /// Something changed underneath (see `actions::noticed_at`).
    notice: Option<String>,
    /// A refused "Save row" without script: what was typed, as the form posted it.
    draft: Option<String>,
    /// The open row's version history, and the version shown in it.
    history: Option<String>,
    version: Option<Id>,
}

#[page("/db/{db_id}")]
pub async fn database_page(cx: &Cx) -> Result<impl View> {
    let db = *db_id(cx)?;
    let query = query_params::<Query>(cx)?;
    let database = store::database(pool(), db).await?.ok_or_not_found()?;
    // Rows with their links, targets loaded once each, rollups and formulas computed.
    // Without script, a row page's picker is searched with `find` (the property) and `q`.
    let find = query.find.zip(query.q.as_deref());
    let read = read::read_finding(pool(), db, find).await?;
    let properties = read.properties;
    let related_pages = read.related_pages;
    let link_options = read.link_options;
    // A property or view whose stored type or settings cannot be read is shown apart, marked;
    // everything else reads it as missing. Reading changes nothing stored.
    let unreadable = store::properties_read(pool(), db).await?.1;
    let (mut views, unreadable_views) = store::views_read(pool(), db).await?;
    // A view saved before a property changed is read as it is now valid.
    for view in &mut views {
        view.config.repair(view.view_type, &properties);
    }
    let view = query
        .view
        .and_then(|id| views.iter().find(|view| view.id == id))
        .or_else(|| views.first())
        .cloned()
        .ok_or_not_found()?;
    let rows = read.rows;
    // A database with rows asks before it moves to the trash; an empty one moves at once.
    let row_count = rows.len();
    let people = HashMap::new();
    // Counts over every row, not only the view's: what an edit or a deletion touches.
    let usage = Usage::of(&properties, &rows);
    // What add-property offers for relations and rollups.
    let databases = store::database_names(pool()).await?;
    let all_properties = store::all_properties(pool()).await?;
    let sources: Vec<RollupSource> = properties
        .iter()
        .filter_map(|property| match &property.kind {
            PropertyKind::Relation(config) => Some((
                property.clone(),
                all_properties
                    .get(&config.database_id)
                    .cloned()
                    .unwrap_or_default(),
            )),
            _ => None,
        })
        .collect();
    let number_formats: NumberFormats = rollups::number_formats(&properties, |other| {
        all_properties.get(&other).cloned().unwrap_or_default()
    });
    let dependents: HashMap<Id, Vec<edit::Dependent>> = properties
        .iter()
        .map(|property| {
            (
                property.id,
                edit::dependents(property, db, &all_properties, &views),
            )
        })
        .collect();
    let draft: Option<Vec<(String, String)>> = query.draft.as_deref().map(|draft| {
        url::form_urlencoded::parse(draft.as_bytes())
            .into_owned()
            .collect()
    });
    // The open row's version history (`&history=1`), and the version picked in it.
    let all = match query.row {
        Some(_) => crate::wiki::linkables(pool()).await?,
        None => Vec::new(),
    };
    let history = match (query.row, &query.history) {
        (Some(row), Some(_)) => {
            let versions = store::versions(pool(), row).await?;
            let selected = match query.version.or_else(|| versions.first().map(|v| v.id)) {
                Some(version) => store::version(pool(), row, version).await?,
                None => None,
            };
            let shown = selected.as_ref().map_or_else(String::new, |version| {
                page_links::shown(&version.body, Some(row), &all, crate::wiki::href)
            });
            Some((row, versions, selected, shown))
        }
        _ => None,
    };
    let backlinks = match query.row {
        Some(row) => crate::wiki::linked_from(pool(), &all, row).await?,
        None => Vec::new(),
    };
    let row_body = match query.row {
        Some(row) => store::row_body(pool(), db, row).await?.unwrap_or_default(),
        None => String::new(),
    };
    // Every page, indented by level: where this database can move.
    let nodes = store::tree(pool()).await?;
    let move_targets: Vec<(String, String, bool)> = nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Page)
        .map(|node| {
            let indent = "\u{2002}".repeat(tree::depth(&nodes, node.id).saturating_sub(1));
            let name = if node.title.is_empty() {
                t(cx, "Untitled")
            } else {
                node.title.clone()
            };
            (
                node.id.to_string(),
                format!("{indent}{name}"),
                database.parent == Some(node.id),
            )
        })
        .collect();
    let editing = query
        .row
        .and_then(|id| rows.iter().find(|row| row.id == id).cloned());
    let ctx = QueryContext {
        user_id: Id::nil(),
        now: jiff::Timestamp::now(),
        time_zone: time_zone(cx),
        members: HashMap::new(),
        // Relations filter by the titles of their linked rows.
        related: related_pages
            .iter()
            .map(|(id, page)| (id.clone(), page.title.clone()))
            .collect(),
    };
    let all_rows = rows.clone();
    let mut rows = query_rows(
        rows,
        &properties,
        &view.config.filter,
        &view.config.sorts,
        &ctx,
    );
    let total = rows.len();
    let search = query.search.as_deref().unwrap_or_default();
    let searching = !search.trim().is_empty();
    let tabs = if !searching {
        "?view=".to_owned()
    } else {
        search_rows(
            &mut rows,
            RowSearch {
                text: search,
                columns: &view_properties(&properties, &view),
                people: &people,
                related_pages: &related_pages,
                number_formats: &number_formats,
                time_zone: &ctx.time_zone,
                tr: &|key| t(cx, key),
            },
        );
        let encoded: String = url::form_urlencoded::byte_serialize(search.as_bytes()).collect();
        format!("?search={encoded}&view=")
    };
    let count = rows.len();
    let rows = with_kept(
        rows,
        &all_rows,
        query.keep.filter(|_| query.chart.is_none()),
    );
    let base = format!("/db/{db}");
    let here = format!("{base}{tabs}{}", view.id);
    let row_href = format!("{here}&row=");
    let view_action = format!("{base}/views/{}", view.id);
    let title_action = format!("{base}/title");
    let title = if database.name.is_empty() {
        t(cx, "Untitled")
    } else {
        database.name.clone()
    };
    let board = (view.view_type == ViewType::Board)
        .then(|| board::columns(&view.config, &properties, &rows))
        .flatten();
    let group = board
        .as_ref()
        .and_then(|board| properties.iter().find(|p| p.id == board.property))
        .cloned();
    let add_property = format!("{base}/properties");
    // What a deleted dependency broke: a relation or rollup lost its target, a formula reads
    // a deleted property. Views mark these columns.
    let (no_people, no_pages) = (HashMap::new(), BTreeMap::new());
    let scope = formula::FillScope {
        tz: "UTC",
        people: &no_people,
        pages: &no_pages,
    };
    let mut broken: HashMap<Id, String> = properties
        .iter()
        .filter_map(|property| {
            let reason = match &property.kind {
                PropertyKind::Formula(config) => formula::preview(
                    &properties,
                    Some(property.id),
                    &config.expression,
                    &mut [],
                    &scope,
                )
                .error
                .map(|error| error.message),
                PropertyKind::Relation(_) | PropertyKind::Rollup(_) => {
                    relations::lost(property, &properties, |database| {
                        all_properties.get(&database).cloned()
                    })
                    .map(|lost| t(cx, lost_text(lost)))
                }
                _ => None,
            }?;
            Some((property.id, reason))
        })
        .collect();
    broken.extend(unreadable_views);
    let edit = EditContext {
        base: base.clone(),
        view: view.id,
        properties: properties.clone(),
        usage,
        dependents,
        databases: databases.clone(),
        sources: sources.clone(),
        broken,
        unreadable,
        references: crate::wiki::REFERENCES
            .iter()
            .map(|(target, label)| ((*target).to_owned(), t(cx, label)))
            .collect(),
    };
    // `?edit=`: the property's editor as a dialog, with a refusal shown in it.
    let edited = query
        .edit
        .and_then(|id| properties.iter().find(|property| property.id == id))
        .cloned();
    // `?change=&to=`: a type change's dry run, to confirm.
    let change = match (
        query.change,
        query.to.as_deref().and_then(PropertyType::parse),
    ) {
        (Some(id), Some(to)) => edits::type_change_counts(pool(), db, id, to).await?.map(
            |(property, converted, cleared)| {
                let (question, detail) = type_change_text(cx, &property, to, converted, cleared);
                (property, to, question, detail)
            },
        ),
        _ => None,
    };
    let page_error = query.error.as_deref().filter(|_| edited.is_none());

    // The page's agent tools for an agent in the browser (WebMCP): this database, or the
    // row open.
    let scope = match &editing {
        Some(row) => oxidt_notes_core::agent::PageScope::Row {
            database: db,
            row: row.id,
        },
        None => oxidt_notes_core::agent::PageScope::Database(db),
    };
    let tools = crate::agent::page_tools(scope);
    let tools_endpoint = crate::page_tools::endpoint(scope);
    // The open row's history address, and its body's form.
    let (history_href, body_action, body_base) = match &editing {
        Some(row) => (
            format!("{here}&row={}&history=1", row.id),
            format!("{base}/rows/{}/body", row.id),
            value_tag(Some(&serde_json::Value::String(row_body.clone()))),
        ),
        None => Default::default(),
    };
    let row_text = t(cx, "Row text");
    Ok(view! {
        let shown = view_properties(&properties, &view);
        let metrics: Vec<_> = shown
            .iter()
            .copied()
            .filter(|p| oxidt_notes_core::chart::numeric(&p.kind))
            .collect();
        let chart = query.chart.filter(|id| metrics.iter().any(|p| p.id == *id));
        document(
            title: &title,
            current: Some(db),
            error: page_error,
            notice: query.notice.as_deref(),
            wide: true,
            if chart.is_none() {
                db_webmcp(endpoint: &tools_endpoint, tools: &tools)
            }
            if let Some(row) = &editing {
                db_row(
                    base: &base,
                    back: &here,
                    back_label: Some(title.as_str()),
                    properties: &properties,
                    row: row,
                    related_pages: &related_pages,
                    link_options: &link_options,
                    number_formats: &number_formats,
                    unreadable: &edit.unreadable,
                    draft: draft.as_deref(),
                    history: Some(history_href.as_str()),
                    trash: true,
                    search: true,
                    related_href: Some("/db/{database}?row={row}"),
                    body_form(
                        action: &body_action,
                        value: &row_body,
                        label: &row_text,
                        base: Some(&body_base),
                        links_from: Some(row.id)
                    )
                )
                <div class="mx-auto grid w-full max-w-3xl gap-6 empty:hidden">
                    crate::wiki::links_without_script(
                        body: &row_body,
                        from: row.id,
                        all: &all
                    )
                    crate::wiki::linked_from_list(items: &backlinks, all: &all)
                </div>
                if let Some((row, versions, selected, shown)) = &history {
                    let close = format!("{here}&row={row}");
                    let link = format!("{close}&history=1");
                    let restore = format!("{base}/rows/{row}/restore");
                    crate::history::history_dialog(
                        close: &close,
                        link: &link,
                        restore: &restore,
                        versions: versions,
                        selected: selected.as_ref(),
                        properties: &properties,
                        body: shown
                    )
                }
            } else if let Some(metric) = chart {
                crate::report::preview(
                    base: &base,
                    source: view.id,
                    back: &here,
                    title: &title,
                    metric: metric,
                    metrics: &metrics,
                    properties: &properties,
                    rows: &rows,
                    formats: &number_formats
                )
            } else {
                page_header(
                    id: "database",
                    action: &title_action,
                    title: &database.name,
                    emoji: database.icon.as_deref()
                )
                <section class="grid grid-cols-[minmax(0,1fr)]">
                    db_toolbar(
                        id: "db",
                        base: &base,
                        href: &tabs,
                        search: Some(search),
                        views: &views,
                        current: view.id,
                        charts: true,
                        properties: &properties,
                        number_formats: Some(&number_formats),
                        edit: Some(&edit),
                        row_href: Some(&row_href),
                        if let Some(first) = metrics
                            .first()
                            .filter(|_| view.view_type != ViewType::Chart) {
                            <a
                                href=(format!("{here}&chart={}", first.id))
                                class="flex items-center gap-2 rounded-field px-2 py-2 hover:bg-base-200"
                            >
                                icon(data: oxidt_icons::CHART)
                                (t(cx, "Preview chart"))
                            </a>
                            <div class="my-1 border-t border-base-300"></div>
                        }
                        <form
                            method="post"
                            action=(format!("{base}/move"))
                            class="grid gap-2 p-1"
                        >
                            <label class="grid gap-1 text-xs text-base-content/60">
                                (t(cx, "Move this database into"))
                                <select name="parent" class="select select-sm w-full">
                                    <option value="" selected=(database.parent.is_none())>
                                        (t(cx, "Top level"))
                                    </option>
                                    for (value, name, selected) in &move_targets {
                                        <option value=(value) selected=(*selected)>(name)</option>
                                    }
                                </select>
                            </label>
                            <button type="submit" class="btn btn-sm">
                                (t(cx, "Move database"))
                            </button>
                        </form>
                        if row_count == 0 {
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
                                    <p>
                                        (if row_count == 1 {
                                            t(cx, "Move this database and its row to the trash?")
                                        } else {
                                            t(cx, "Move this database and its {n} rows to the trash?").replace(
                                                "{n}",
                                                &row_count.to_string(),
                                            )
                                        })
                                    </p>
                                    <p class="text-xs text-base-content/55">
                                        (t(cx, "You can restore it from the trash."))
                                    </p>
                                    <button type="submit" class="btn btn-sm">
                                        (t(cx, "Move to trash"))
                                    </button>
                                </form>
                            </details>
                        }
                    )
                    <div data-view-body="">
                        if searching {
                            <div
                                class="flex items-center gap-3 py-2 text-sm"
                                role="status"
                                data-search-results=""
                            >
                                <span class="text-base-content/70">
                                    (if count == 0 {
                                        t(cx, "No matching rows")
                                    } else {
                                        t(cx, "{count} of {total} rows")
                                            .replace("{count}", &count.to_string())
                                            .replace("{total}", &total.to_string())
                                    })
                                </span>
                                <a
                                    href=(format!("{base}?view={}", view.id))
                                    data-clear-search=""
                                    class="link link-hover"
                                >
                                    (t(cx, "Clear search"))
                                </a>
                            </div>
                        }
                        match view.view_type {
                            _ if searching && rows.is_empty() => {
                                // The empty state above keeps the saved filter intact.


                            }
                            ViewType::Chart => {
                                crate::report::saved(
                                    action: &view_action,
                                    config: view.config.chart.unwrap_or_default(),
                                    properties: &properties,
                                    shown: &shown,
                                    rows: &rows,
                                    formats: &number_formats
                                )
                            }
                            ViewType::Board => {
                                if let (Some(board), Some(group)) = (&board, &group) {
                                    db_board(
                                        id: "board",
                                        base: &base,
                                        view_action: &view_action,
                                        board: board,
                                        group: group,
                                        view: &view,
                                        rows: &rows,
                                        properties: &properties,
                                        people: &people,
                                        related_pages: &related_pages,
                                        row_href: &row_href,
                                        number_formats: Some(&number_formats)
                                    )
                                } else {
                                    // `board::repair` found no status or select to group by.
                                    <div class="grid max-w-md gap-3 py-6 text-sm">
                                        <p>
                                            (t(
                                                cx,
                                                "A board sorts rows into columns by a status or select property. This database has none yet.",
                                            ))
                                        </p>
                                        <form method="post" action=(&add_property)>
                                            <input type="hidden" name="name" value=(t(cx, "Status"))>
                                            <input type="hidden" name="type" value="status">
                                            <button type="submit" class="btn btn-primary btn-sm">
                                                (t(cx, "Add a Status property"))
                                            </button>
                                        </form>
                                    </div>
                                }
                            }
                            ViewType::List => {
                                db_list(
                                    base: &base,
                                    properties: &properties,
                                    view: &view,
                                    rows: &rows,
                                    people: &people,
                                    related_pages: &related_pages,
                                    row_href: &row_href,
                                    number_formats: Some(&number_formats)
                                )
                            }
                            _ => {
                                db_grid(
                                    id: "table",
                                    base: &base,
                                    properties: &properties,
                                    view: &view,
                                    rows: &rows,
                                    people: &people,
                                    related_pages: &related_pages,
                                    row_href: Some(&row_href),
                                    databases: &databases,
                                    sources: &sources,
                                    link_options: Some(&link_options),
                                    related_href: Some("/db/{database}?row={row}"),
                                    number_formats: Some(&number_formats),
                                    edit: Some(&edit),
                                    search: true
                                )
                            }
                        }
                    </div>
                </section>
                if let Some(property) = &edited {
                    // Shown without script (`modal-open`); `db_script` opens it as a modal
                    // (focus inside, Escape closes) and goes to `data-close-href` when it closes.
                    <dialog
                        aria-labelledby="edit-title"
                        data-close-href=(&here)
                        class="modal modal-open"
                    >
                        <div
                            class="modal-box max-h-[85dvh] max-w-sm p-3 max-sm:w-full max-sm:max-w-none max-sm:self-end max-sm:rounded-b-none max-sm:pt-0 max-sm:pb-[max(1rem,env(safe-area-inset-bottom))] max-sm:[&_:is(.input,.select,.textarea)]:text-base max-sm:[&_:is(.input,.select,.btn)]:min-h-10"
                        >
                            <div
                                class="mb-1 flex items-center justify-between px-1 max-sm:sticky max-sm:top-0 max-sm:z-10 max-sm:bg-base-100 max-sm:py-2"
                            >
                                <h2 id="edit-title" class="text-sm font-medium">
                                    (t(cx, "Edit property"))
                                </h2>
                                <a
                                    href=(&here)
                                    aria-label=(t(cx, "Close"))
                                    class="btn btn-ghost btn-sm btn-square"
                                >
                                    icon(data: oxidt_icons::CLOSE)
                                </a>
                            </div>
                            db_property_edit(
                                id: "edit",
                                property: property,
                                edit: &edit,
                                error: query.error.as_deref()
                            )
                        </div>
                        <a href=(&here) class="modal-backdrop" tabindex="-1">
                            (t(cx, "Close"))
                        </a>
                    </dialog>
                }
                if let Some((property, to, question, detail)) = &change {
                    // Shown without script (`modal-open`); `db_script` opens it as a modal
                    // (focus inside, Escape closes) and goes to `data-close-href` when it closes.
                    <dialog
                        aria-labelledby="change-title"
                        data-close-href=(&here)
                        class="modal modal-open"
                    >
                        <form
                            method="post"
                            action=(format!("{base}/properties/{}", property.id))
                            class="modal-box grid max-w-sm gap-3 p-4 text-sm"
                        >
                            <h2 id="change-title" class="font-medium">(question)</h2>
                            <p>(detail)</p>
                            <p class="text-xs text-base-content/60">
                                (t(
                                    cx,
                                    "Views drop the filters and sorts that no longer fit, and a board grouped by it groups by another property.",
                                ))
                            </p>
                            <input type="hidden" name="action" value="type">
                            <input type="hidden" name="to" value=(to.as_str())>
                            <div class="flex justify-end gap-2">
                                <a
                                    href=(format!("{here}&edit={}", property.id))
                                    class="btn btn-ghost btn-sm"
                                >
                                    (t(cx, "Cancel"))
                                </a>
                                <button type="submit" class="btn btn-primary btn-sm">
                                    (t(cx, "Change type"))
                                </button>
                            </div>
                        </form>
                        <a href=(&here) class="modal-backdrop" tabindex="-1">
                            (t(cx, "Close"))
                        </a>
                    </dialog>
                }
            }
        )
    }
    // A big view: boxing keeps its type within the compiler's limits.
    .boxed())
}
