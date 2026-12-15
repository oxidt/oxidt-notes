//! A local page that renders oxidt-notes' components with sample data, in a light and a dark
//! column side by side. Run it with `just gallery`.
//!
//! The components are compiled straight from `../src/components`, so the page always shows
//! the registry's current code.

use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    ComputeInput, DatabaseRow, DatabaseView, Id, Member, NumberFormats, Property, PropertyKind,
    QueryContext, RelatedPage, RollupTarget, TimestampMillis, ViewConfig, ViewType,
    board::{self, Board},
    compute,
    edit::{self, Usage},
    formula, query_rows, rollups,
    tree::{Node, NodeKind},
};
use serde_json::{Value, json};
use topcoat::{
    Result,
    asset::{Asset, AssetBundle, RouterBuilderAssetExt},
    context::Cx,
    router::{module_router, page, query_params},
    view::{View, ViewExt, component, view},
};

// The components import each other through `super::`, so they live in one module, as in an
// app.
#[allow(dead_code)]
#[path = "../../src/components"]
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
    pub mod db_table;
    pub mod db_toolbar;
    pub mod db_types;
    pub mod db_views;
    #[path = "../../gallery/src/notes_text.rs"]
    pub mod notes_text;
    pub mod notice;
    pub mod page_header;
    pub mod page_tree;
    pub mod trash_list;
    pub mod version_history;
}

use components::db_board::db_board;
use components::db_grid::db_grid;
use components::db_list::db_list;
use components::db_property_edit::{EditContext, db_property_edit};
use components::db_table::db_table;
use components::db_toolbar::db_toolbar;
use components::notice::notice;
use components::page_header::page_header;
use components::page_tree::{TreeLinks, page_tree};
use components::trash_list::{TrashItem, TrashKind, trash_list};
use components::version_history::{VersionEntry, VersionShown, version_history};
use oxidt_notes_core::history::{VersionKind, row_snapshot};

/// The gallery has no storage: forms post here and get a 404.
const LINKS: TreeLinks<'static> = TreeLinks {
    page_href: "#page-",
    database_href: "#database-",
    new_page: "/gallery/pages",
    new_database: "/gallery/databases",
};

const CSS: Asset = topcoat::tailwind::stylesheet!();

#[tokio::main]
async fn main() {
    topcoat::start(
        module_router!()
            .assets(AssetBundle::load().unwrap())
            .build(),
    )
    .await
    .unwrap();
}

#[query_params(error = bad_request)]
struct HomeQuery {
    history: Option<String>,
}

#[page]
async fn home(cx: &Cx) -> Result<impl View> {
    let sample = Sample::new();
    // `?history=1` opens version_history over the page, as an app opens it.
    let history = query_params::<HomeQuery>(cx)?.history.is_some();

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en" data-theme="light">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <title>"oxidt-notes gallery"</title>
                // No favicon file: an empty one keeps the browser from asking for it.
                <link rel="icon" href="data:,">
                <link rel="stylesheet" href=(CSS)>
                topcoat::dev::script()
            </head>
            <body class="bg-base-200">
                <header class="px-6 py-8 max-w-7xl mx-auto">
                    <h1 class="font-serif text-4xl">"oxidt-notes gallery"</h1>
                    <nav class="mt-2 flex gap-3 text-sm">
                        <a href="?" class="link">"English"</a>
                        <a href="?lang=de" class="link">"Deutsch"</a>
                    </nav>
                    <p class="text-base-content/60 mt-2 max-w-2xl">
                        "One sample database through the registry's components, light and "
                        "dark. The view hides a column, filters out done tasks and sorts by "
                        "estimate. Menus and editors open; their forms have nowhere to post."
                    </p>
                </header>
                <main
                    class="grid xl:grid-cols-2 gap-px bg-base-300 border-y border-base-300"
                >
                    themed(theme: "light", sample: &sample)
                    themed(theme: "dark", sample: &sample)
                </main>
                if history {
                    history_overlay(sample: &sample)
                }
            </body>
        </html>
    })
}

/// version_history over the page, with a row's version.
#[component]
async fn history_overlay(cx: &Cx, sample: &Sample) -> Result<impl View> {
    let versions = vec![
        VersionEntry {
            id: Id::from_u128(3),
            kind: VersionKind::Conflict,
            actor: "You".to_owned(),
            at: "Today 14:05".to_owned(),
        },
        VersionEntry {
            id: Id::from_u128(2),
            kind: VersionKind::Edit,
            actor: "Agent".to_owned(),
            at: "Today 13:40".to_owned(),
        },
        VersionEntry {
            id: Id::from_u128(1),
            kind: VersionKind::Restore,
            actor: "You".to_owned(),
            at: "Nov 12, 09:15".to_owned(),
        },
    ];
    let shown = VersionShown {
        id: Id::from_u128(2),
        kind: VersionKind::Edit,
        title: &sample.rows[0].title,
        has_text: true,
        snapshot: Some(&sample.snapshot),
    };
    Ok(view! {
        version_history(
            close: "/",
            link: "/?history=1",
            restore: "/gallery/restore",
            versions: &versions,
            selected: Some(&shown),
            properties: &sample.properties,
            <p class="leading-7">"Draft the brief, then ask for a review."</p>
        )
    })
}

#[component]
async fn themed(cx: &Cx, theme: &str, sample: &Sample) -> Result<impl View> {
    // Popover ids must be unique on the page, and both columns render the same sample.
    let trash = format!("{theme}-trash");
    let (grid, header, board) = (
        format!("{theme}-grid"),
        format!("{theme}-header"),
        format!("{theme}-board"),
    );
    Ok(view! {
        <section
            data-theme=(theme)
            class="min-w-0 bg-base-100 text-base-content p-6 space-y-6"
        >
            <p class="text-xs uppercase tracking-widest text-base-content/50">
                (theme)
            </p>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">
                    "page_tree · the sidebar, one page open"
                </h2>
                <div class="max-w-64 rounded-box bg-base-200 p-3">
                    page_tree(
                        nodes: &sample.nodes,
                        current: Some(sample.nodes[1].id),
                        links: &LINKS
                    )
                </div>
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">"notice · after a move to the trash"</h2>
                notice(
                    message: "Moved “Launch plan” and the 2 pages and databases inside it to the trash.",
                    undo: Some("/gallery/trash/restore")
                )
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">
                    "trash_list · roots, restore, delete forever"
                </h2>
                trash_list(id: &trash, base: "/gallery/trash", items: &sample.trash)
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">"version_history · a dialog"</h2>
                <a href="/?history=1" class="link text-sm">"Open it over this page"</a>
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">
                    "page_header · icon and title, edited in place"
                </h2>
                <div>
                    page_header(
                        id: &header,
                        action: "/gallery/title",
                        title: "Tasks",
                        emoji: Some("✅")
                    )
                </div>
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">
                    "db_toolbar + db_grid · the filtered, sorted view, editable"
                </h2>
                <div>
                    db_toolbar(
                        id: &grid,
                        base: "/gallery/db",
                        href: "#view-",
                        views: &sample.views,
                        current: sample.open.id,
                        properties: &sample.properties,
                        number_formats: Some(&sample.number_formats),
                        edit: Some(&sample.edit),
                        <p class="px-2 py-1.5 text-base-content/55">
                            "The database's own actions go here."
                        </p>
                    )
                    db_grid(
                        id: &grid,
                        base: "/gallery/db",
                        properties: &sample.properties,
                        view: &sample.open,
                        rows: &sample.open_rows,
                        people: &sample.people,
                        related_pages: &sample.related_pages,
                        row_href: Some("#row-"),
                        databases: &sample.databases,
                        sources: &sample.sources,
                        link_options: Some(&sample.link_options),
                        related_href: Some("#{database}-{row}"),
                        number_formats: Some(&sample.number_formats),
                        edit: Some(&sample.edit)
                    )
                </div>
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">
                    "db_property_edit · a number with a unit, a status, a formula"
                </h2>
                <div class="grid gap-4 sm:grid-cols-3">
                    for (at, property) in sample.edited.iter().enumerate() {
                        let edit_id = format!("{theme}-edit-{at}");
                        <div class="rounded-box border border-base-300 p-2">
                            db_property_edit(
                                id: &edit_id,
                                property: property,
                                edit: &sample.edit
                            )
                        </div>
                    }
                </div>
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">"db_board · grouped by status"</h2>
                db_board(
                    id: &board,
                    base: "/gallery/db",
                    view_action: "/gallery/db/views/board",
                    board: &sample.board_columns,
                    group: &sample.board_group,
                    view: &sample.board,
                    rows: &sample.rows,
                    properties: &sample.properties,
                    people: &sample.people,
                    related_pages: &sample.related_pages,
                    row_href: "#row-",
                    number_formats: Some(&sample.number_formats)
                )
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">"db_list · priority and due date"</h2>
                db_list(
                    base: "/gallery/db",
                    properties: &sample.properties,
                    view: &sample.list,
                    rows: &sample.rows,
                    people: &sample.people,
                    related_pages: &sample.related_pages,
                    row_href: "#row-"
                )
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">
                    "db_table · all rows, every property type"
                </h2>
                <div class="table-wrap overflow-x-auto">
                    db_table(
                        properties: &sample.properties,
                        view: &sample.all,
                        rows: &sample.rows,
                        people: &sample.people,
                        related_pages: &sample.related_pages,
                        row_href: Some("#row-")
                    )
                </div>
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">"db_table · a filtered, sorted view"</h2>
                <div class="table-wrap overflow-x-auto">
                    db_table(
                        properties: &sample.properties,
                        view: &sample.open,
                        rows: &sample.open_rows,
                        people: &sample.people,
                        related_pages: &sample.related_pages
                    )
                </div>
            </div>
            <div class="space-y-2">
                <h2 class="font-mono text-sm">"db_table · no rows"</h2>
                <div class="table-wrap overflow-x-auto">
                    db_table(
                        properties: &sample.properties,
                        view: &sample.open,
                        rows: &[],
                        people: &sample.people,
                        related_pages: &sample.related_pages
                    )
                </div>
            </div>
        </section>
    }
    // A big view: boxing keeps its type within the compiler's limits.
    .boxed())
}

/// A tasks database that links to a projects database.
struct Sample {
    /// A small page tree for the sidebar.
    nodes: Vec<Node>,
    /// What trash_list shows.
    trash: Vec<TrashItem>,
    /// A version of the first row, for version_history.
    snapshot: oxidt_notes_core::history::RowSnapshot,
    properties: Vec<Property>,
    rows: Vec<DatabaseRow>,
    all: DatabaseView,
    open: DatabaseView,
    open_rows: Vec<DatabaseRow>,
    /// What the add-property menu offers for relations and rollups, and the rows a relation
    /// cell can link to.
    databases: Vec<(Id, String)>,
    sources: Vec<(Property, Vec<Property>)>,
    link_options: HashMap<Id, Vec<(Id, String)>>,
    /// The tabs: Open, Board and List.
    views: Vec<DatabaseView>,
    board: DatabaseView,
    board_group: Property,
    board_columns: Board,
    list: DatabaseView,
    people: HashMap<Id, Member>,
    related_pages: BTreeMap<String, RelatedPage>,
    /// How rollups show their numbers, and what the property editor needs.
    number_formats: NumberFormats,
    edit: EditContext,
    /// The properties whose editors the gallery shows open.
    edited: Vec<Property>,
}

fn property(name: &str, property_type: &str, config: Value) -> Property {
    Property::from_stored(
        &Id::now_v7().to_string(),
        name.to_owned(),
        property_type,
        &config.to_string(),
        0,
    )
    .unwrap()
}

fn row(title: &str, by: Id, day: i64, values: Vec<(Id, Value)>) -> DatabaseRow {
    let at = TimestampMillis::from_millis(1_793_000_000_000 + day * 86_400_000);
    DatabaseRow {
        id: Id::now_v7(),
        title: title.to_owned(),
        icon: None,
        position: day,
        version: 0,
        created_at: at,
        created_by: by,
        updated_at: at,
        updated_by: by,
        has_content: false,
        values: values
            .into_iter()
            .map(|(id, value)| (id.to_string(), value))
            .collect(),
        hidden_links: BTreeMap::new(),
        preview: None,
    }
}

fn view(name: &str, config: ViewConfig) -> DatabaseView {
    DatabaseView {
        id: Id::now_v7(),
        name: name.to_owned(),
        view_type: ViewType::Table,
        config,
        position: 0,
    }
}

impl Sample {
    fn new() -> Self {
        let (ada, linus) = (Id::now_v7(), Id::now_v7());
        let member = |name: &str, email: &str| Member {
            name: name.to_owned(),
            email: email.to_owned(),
        };
        let people = HashMap::from([
            (ada, member("Ada Lovelace", "ada@example.com")),
            (linus, member("Linus Torvalds", "linus@example.com")),
        ]);

        // The projects database that tasks link to.
        let projects_db = Id::now_v7();
        let budget = property(
            "Budget",
            "number",
            json!({ "format": "currency", "currency": "EUR" }),
        );
        let project_properties = vec![property("Name", "title", json!({})), budget.clone()];
        let projects = [
            row("Website relaunch", ada, 0, vec![(budget.id, json!(12_500))]),
            row("Mobile app", linus, 0, vec![(budget.id, json!(48_000))]),
        ];
        let related_pages: BTreeMap<String, RelatedPage> = projects
            .iter()
            .map(|project| {
                let page = RelatedPage {
                    title: project.title.clone(),
                    icon: None,
                    database_id: projects_db,
                    key: None,
                    href: None,
                };
                (project.id.to_string(), page)
            })
            .collect();
        let project_rows: HashMap<String, DatabaseRow> = projects
            .iter()
            .map(|project| (project.id.to_string(), project.clone()))
            .collect();

        let option =
            |id: &str, name: &str, color: &str| json!({ "id": id, "name": name, "color": color });
        let status = property(
            "Status",
            "status",
            json!({ "options": [
                { "id": "todo", "name": "To do", "color": "gray", "group": "todo" },
                { "id": "doing", "name": "In progress", "color": "blue", "group": "in_progress" },
                { "id": "done", "name": "Done", "color": "green", "group": "done" },
            ] }),
        );
        let priority = property(
            "Priority",
            "select",
            json!({ "options": [
                option("high", "High", "red"),
                option("medium", "Medium", "orange"),
                option("low", "Low", "default"),
            ] }),
        );
        let tags = property(
            "Tags",
            "multi_select",
            json!({ "options": [
                option("design", "Design", "purple"),
                option("backend", "Backend", "brown"),
                option("bug", "Bug", "pink"),
                option("docs", "Docs", "yellow"),
            ] }),
        );
        let estimate = property(
            "Estimate",
            "number",
            json!({ "format": "number_with_commas", "unit": "h", "decimals": 1 }),
        );
        let progress = property("Progress", "number", json!({ "format": "percent" }));
        let due = property("Due", "date", json!({}));
        let owner = property("Owner", "person", json!({}));
        let billable = property("Billable", "checkbox", json!({}));
        let link = property("Link", "url", json!({}));
        let contact = property("Contact", "email", json!({}));
        let key = property("Key", "unique_id", json!({ "prefix": "TASK" }));
        let project = property("Project", "relation", json!({ "database_id": projects_db }));
        let project_budget = property(
            "Project budget",
            "rollup",
            json!({
                "relation_property_id": project.id,
                "target_property_id": budget.id,
                "function": "sum",
            }),
        );
        let remaining = property(
            "Remaining (h)",
            "formula",
            json!({ "expression": "prop(\"Estimate\") * (1 - prop(\"Progress\"))" }),
        );
        let days_left = property(
            "Days left",
            "formula",
            json!({ "expression": "dateBetween(prop(\"Due\"), now(), \"days\")" }),
        );
        let notes = property("Notes", "text", json!({}));
        let created = property("Created", "created_time", json!({}));
        let mut properties = vec![
            property("Task", "title", json!({})),
            key.clone(),
            status.clone(),
            priority.clone(),
            tags.clone(),
            owner.clone(),
            due.clone(),
            estimate.clone(),
            progress.clone(),
            remaining,
            days_left,
            billable.clone(),
            project.clone(),
            project_budget,
            link.clone(),
            contact.clone(),
            notes.clone(),
            created,
        ];

        // An app saves a formula through `formula::checked`, which stores its result type.
        for at in 0..properties.len() {
            if matches!(properties[at].kind, PropertyKind::Formula(_)) {
                let candidate = properties.remove(at);
                let checked = formula::checked(&properties, candidate).unwrap();
                properties.insert(at, checked);
            }
        }

        let mut rows = vec![
            row(
                "Design the new landing page",
                ada,
                1,
                vec![
                    (key.id, json!(1)),
                    (status.id, json!("doing")),
                    (priority.id, json!("high")),
                    (tags.id, json!(["design"])),
                    (owner.id, json!([ada])),
                    (due.id, json!({ "start": "2026-11-20", "end": null })),
                    (estimate.id, json!(16)),
                    (progress.id, json!(0.25)),
                    (billable.id, json!(true)),
                    (project.id, json!([projects[0].id])),
                    (link.id, json!("https://example.com/briefs/landing")),
                    (contact.id, json!("client@example.com")),
                    (
                        notes.id,
                        json!("Hero, pricing and footer. Copy comes from marketing on Tuesday."),
                    ),
                ],
            ),
            row(
                "Fix push notifications on Android",
                linus,
                2,
                vec![
                    (key.id, json!(2)),
                    (priority.id, json!("medium")),
                    (tags.id, json!(["backend", "bug"])),
                    (owner.id, json!([linus, ada])),
                    (
                        due.id,
                        json!({ "start": "2026-11-14T09:00:00Z", "end": "2026-11-14T17:30:00Z" }),
                    ),
                    (estimate.id, json!(1250.5)),
                    (progress.id, json!(0)),
                    (project.id, json!([projects[1].id, projects[0].id])),
                ],
            ),
            row(
                "Write the API guide",
                ada,
                3,
                vec![
                    (key.id, json!(3)),
                    (status.id, json!("done")),
                    (priority.id, json!("low")),
                    (tags.id, json!(["docs"])),
                    (estimate.id, json!(6)),
                    (progress.id, json!(1)),
                    (billable.id, json!(true)),
                ],
            ),
            row("", linus, 4, vec![(key.id, json!(4))]),
        ];

        let no_links = BTreeMap::new();
        let targets = HashMap::from([(
            projects_db,
            RollupTarget {
                properties: &project_properties,
                rows: &project_rows,
                related_pages: &no_links,
            },
        )]);
        compute(
            &properties,
            &mut rows,
            &ComputeInput {
                tz: "Europe/Berlin",
                people: &people,
                related_pages: &related_pages,
                targets: &targets,
            },
        );

        let all = view("All", ViewConfig::for_properties(&properties));

        // Hide Notes, leave out done tasks, largest estimate first.
        let mut open_config = ViewConfig::for_properties(&properties);
        for column in &mut open_config.columns {
            column.hidden = column.property_id == notes.id;
        }
        open_config.filter = serde_json::from_value(json!({
            "op": "and",
            "children": [{ "property_id": status.id, "operator": "is_not", "value": ["done"] }],
        }))
        .unwrap();
        open_config.sorts = serde_json::from_value(json!([
            { "property_id": estimate.id, "direction": "desc" },
        ]))
        .unwrap();
        open_config
            .validate(ViewType::Table, &properties)
            .expect("the sample view is valid");
        let ctx = QueryContext {
            user_id: ada,
            now: jiff::Timestamp::now(),
            time_zone: jiff::tz::TimeZone::UTC,
            members: people
                .iter()
                .map(|(id, member)| (*id, member.name.clone()))
                .collect(),
            related: related_pages
                .iter()
                .map(|(id, page)| (id.clone(), page.title.clone()))
                .collect(),
        };
        let open_rows = query_rows(
            rows.clone(),
            &properties,
            &open_config.filter,
            &open_config.sorts,
            &ctx,
        );
        let open = view("Open", open_config);

        // A board by status with priority and due date on the cards, and a list with the same.
        let mut board_config = ViewConfig::for_view(ViewType::Board, &properties);
        board_config.card_properties = vec![priority.id, due.id];
        let board_columns = board::columns(&board_config, &properties, &rows).unwrap();
        let board_group = status.clone();
        let mut board = view("Board", board_config.clone());
        board.view_type = ViewType::Board;
        let mut list = view("List", board_config);
        list.view_type = ViewType::List;
        let views = vec![open.clone(), board.clone(), list.clone()];
        let databases = vec![(projects_db, "Projects".to_owned())];
        let sources = vec![(project.clone(), project_properties.clone())];
        let link_options = HashMap::from([(
            projects_db,
            projects.iter().map(|p| (p.id, p.title.clone())).collect(),
        )]);

        let node = |title: &str, kind: NodeKind, icon: Option<&str>, parent: Option<Id>| Node {
            id: Id::now_v7(),
            parent,
            kind,
            title: title.to_owned(),
            icon: icon.map(str::to_owned),
        };
        let projects_page = node("Projects", NodeKind::Page, Some("🚀"), None);
        let launch = node("Launch plan", NodeKind::Page, None, Some(projects_page.id));
        let nodes = vec![
            node("Tasks", NodeKind::Database, None, None),
            launch.clone(),
            node("Checklist", NodeKind::Page, Some("✅"), Some(launch.id)),
            node("Bugs", NodeKind::Database, None, Some(projects_page.id)),
            projects_page,
            node("", NodeKind::Page, None, None),
        ];

        let all_properties = HashMap::from([
            (Id::nil(), properties.clone()),
            (projects_db, project_properties.clone()),
        ]);
        let number_formats = rollups::number_formats(&properties, |database| {
            all_properties.get(&database).cloned().unwrap_or_default()
        });
        let dependents = properties
            .iter()
            .map(|p| {
                (
                    p.id,
                    edit::dependents(p, Id::nil(), &all_properties, &views),
                )
            })
            .collect();
        let edited = ["Estimate", "Status", "Remaining (h)"]
            .iter()
            .filter_map(|name| properties.iter().find(|p| p.name == *name).cloned())
            .collect();
        let edit = EditContext {
            base: "/gallery/db".to_owned(),
            view: open.id,
            properties: properties.clone(),
            usage: Usage::of(&properties, &rows),
            dependents,
            databases: databases.clone(),
            sources: sources.clone(),
            broken: HashMap::new(),
            unreadable: Vec::new(),
            references: Vec::new(),
        };

        let trash = vec![
            TrashItem {
                id: Id::from_u128(10),
                kind: TrashKind::Page,
                title: "Launch plan".to_owned(),
                deleted: "Today 14:05".to_owned(),
                inside: 2,
                database: None,
            },
            TrashItem {
                id: Id::from_u128(11),
                kind: TrashKind::Row,
                title: "Draft the brief".to_owned(),
                deleted: "Today 13:12".to_owned(),
                inside: 0,
                database: Some("Tasks".to_owned()),
            },
            TrashItem {
                id: Id::from_u128(12),
                kind: TrashKind::Database,
                title: String::new(),
                deleted: "Nov 12, 09:15".to_owned(),
                inside: 0,
                database: None,
            },
        ];
        let snapshot = row_snapshot(&properties, &rows[0], "Draft the brief.");
        Self {
            trash,
            snapshot,
            number_formats,
            edit,
            edited,
            nodes,
            properties,
            rows,
            all,
            open,
            open_rows,
            databases,
            sources,
            link_options,
            views,
            board,
            board_group,
            board_columns,
            list,
            people,
            related_pages,
        }
    }
}
