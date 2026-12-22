//! Storage and handler tests against Postgres: each test gets a fresh database from
//! `DATABASE_URL` with the migrations applied (`#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]`).

use oxidt_notes_core::{
    Id, Property, PropertyKind, PropertyType, RelationConfig, RelationLimit, formula,
    numbers::NumberStyle,
};
use serde_json::json;
use sqlx::{PgPool, Row};

use oxidt_notes_postgres::{
    changes,
    keys::{Created, Key},
};

use crate::links::{self, Outcome};
use crate::{read, store, wiki};

async fn database(pool: &PgPool, name: &str) -> Id {
    let id = store::create_database(pool, "", None).await.unwrap();
    store::rename_database(pool, id, name).await.unwrap();
    id
}

async fn property(pool: &PgPool, database: Id, name: &str, kind: PropertyKind) -> Property {
    let id = store::add_property(pool, database, name, &kind)
        .await
        .unwrap();
    property_of(pool, database, id).await
}

async fn property_of(pool: &PgPool, database: Id, id: Id) -> Property {
    store::properties(pool, database)
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.id == id)
        .unwrap()
}

fn relation(target: Id, limit: RelationLimit) -> PropertyKind {
    PropertyKind::Relation(RelationConfig {
        database_id: target,
        limit,
        synced_property_id: None,
        primary: true,
        two_way: None,
    })
}

/// A two-way pair from `a` to `b`: the primary in `a` and its synced side in `b`.
async fn pair(pool: &PgPool, a: Id, b: Id, limit: RelationLimit) -> (Property, Property) {
    let primary = property(pool, a, "Link", relation(b, limit)).await;
    let synced = property(
        pool,
        b,
        "Back",
        PropertyKind::Relation(RelationConfig::synced(a, primary.id)),
    )
    .await;
    let PropertyKind::Relation(config) = &primary.kind else {
        unreachable!()
    };
    let paired = PropertyKind::Relation(RelationConfig {
        synced_property_id: Some(synced.id),
        ..config.one_way()
    });
    store::set_kind(pool, primary.id, &paired).await.unwrap();
    (
        property_of(pool, a, primary.id).await,
        property_of(pool, b, synced.id).await,
    )
}

async fn row(pool: &PgPool, database: Id, title: &str) -> Id {
    let id = store::add_row(pool, database, title).await.unwrap();
    store::set_row_title(pool, database, id, title, None)
        .await
        .unwrap();
    id
}

/// Every stored link as `(property, row, related row)`.
async fn links_of(pool: &PgPool) -> Vec<(Id, Id, Id)> {
    sqlx::query("SELECT property_id, row_id, related_row_id FROM links ORDER BY position")
        .fetch_all(pool)
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1), r.get(2)))
        .collect()
}

fn ids(ids: &[Id]) -> Vec<String> {
    ids.iter().map(Id::to_string).collect()
}

fn refs(values: &[String]) -> Vec<&str> {
    values.iter().map(String::as_str).collect()
}

/// Run separately from the agent test, which also owns the process-wide pool.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
#[ignore = "just browser bundles the assets and runs this test alone"]
async fn browser_controls(pool: PgPool) {
    let db = database(&pool, "Launch checklist").await;
    let hours = property(&pool, db, "Hours", PropertyKind::Number(Default::default())).await;
    let progress = property(
        &pool,
        db,
        "Progress",
        PropertyKind::Number(oxidt_notes_core::NumberConfig {
            format: oxidt_notes_core::NumberFormat::Percent,
            ..Default::default()
        }),
    )
    .await;
    let team = property(&pool, db, "Team", PropertyKind::Text).await;
    for name in [
        "Owner",
        "Website",
        "Notes",
        "Extra information and follow-up for this project",
    ] {
        property(&pool, db, name, PropertyKind::Text).await;
    }
    for (name, value) in [
        ("Review copy", 6),
        ("Invite testers", 2),
        ("Publish docs", 4),
    ] {
        let id = row(&pool, db, name).await;
        let group = if value == 2 { "Growth" } else { "Delivery" };
        store::set_value(&pool, db, id, team.id, Some(&json!(group)), None)
            .await
            .unwrap();
        store::set_value(&pool, db, id, hours.id, Some(&json!(value)), None)
            .await
            .unwrap();
        if value == 4 {
            store::set_value(&pool, db, id, progress.id, Some(&json!(0.75)), None)
                .await
                .unwrap();
        }
    }
    // A long table with values that do not fit a phone.
    let long = database(&pool, "Long values").await;
    let size = json!({ "expression": "1 + 1", "result_type": "number" });
    let size = PropertyKind::parse(oxidt_notes_core::PropertyType::Formula, Some(&size)).unwrap();
    let stage = json!({ "options": [{ "id": "now", "name": "Now", "color": "blue" }] });
    let stage = PropertyKind::parse(oxidt_notes_core::PropertyType::Select, Some(&stage)).unwrap();
    let mut wide = Vec::new();
    for (name, kind) in [
        ("Link", PropertyKind::Url),
        ("Note", PropertyKind::Text),
        ("Size", size),
        ("Done", PropertyKind::Checkbox),
        ("Stage", stage),
    ] {
        wide.push(property(&pool, long, name, kind).await);
    }
    for number in 1..=30 {
        let id = row(&pool, long, &format!("Row {number}")).await;
        if number == 1 {
            let title = format!("Row 1 {}", "with a title longer than a phone ".repeat(4));
            store::set_row_title(&pool, long, id, title.trim(), None)
                .await
                .unwrap();
            let word = "unbroken".repeat(20);
            let link = format!("https://example.com/{word}");
            for (property, value) in [(&wide[0], &link), (&wide[1], &word)] {
                store::set_value(&pool, long, id, property.id, Some(&json!(value)), None)
                    .await
                    .unwrap();
            }
        }
    }
    let all = store::properties(&pool, long).await.unwrap();
    for kind in [
        oxidt_notes_core::ViewType::List,
        oxidt_notes_core::ViewType::Board,
    ] {
        let mut config = oxidt_notes_core::ViewConfig::for_view(kind, &all);
        config.card_properties = wide.iter().map(|property| property.id).collect();
        store::add_view(&pool, long, "", kind, &config)
            .await
            .unwrap();
    }
    crate::POOL.set(pool).unwrap();
    let assets = topcoat::asset::AssetBundle::load_dir("target/browser-assets").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/db/{db}", listener.local_addr().unwrap());
    let long_url = format!("http://{}/db/{long}", listener.local_addr().unwrap());
    let browser = tokio::task::spawn_blocking(move || {
        std::process::Command::new("bun")
            .args(["browser.js", &url, &long_url])
            .status()
            .unwrap()
    });
    tokio::select! {
        result = axum::serve(listener, crate::app(assets)) => panic!("server stopped: {result:?}"),
        status = browser => assert!(status.unwrap().success()),
    }
}

/// #1: a cell write names a row of another database; nothing may be written.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_relation_write_for_a_row_of_another_database_writes_nothing(pool: PgPool) {
    let (a, b, t) = (
        database(&pool, "A").await,
        database(&pool, "B").await,
        database(&pool, "T").await,
    );
    let link = property(&pool, a, "Link", relation(t, RelationLimit::None)).await;
    let foreign = row(&pool, b, "Not in A").await;
    let target = row(&pool, t, "Target").await;
    let outcome = links::save_cell(&pool, a, foreign, &link, &refs(&ids(&[target])))
        .await
        .unwrap();
    assert_eq!(outcome, Outcome::NotFound);
    assert!(links_of(&pool).await.is_empty());
    // The row form path, too.
    let fields = vec![(format!("p_{}", link.id), target.to_string())];
    let outcome = links::save_row_form(
        &pool,
        a,
        foreign,
        &[link],
        &fields,
        None,
        &NumberStyle::ENGLISH,
    )
    .await
    .unwrap();
    assert_eq!(outcome, Outcome::NotFound);
    assert!(links_of(&pool).await.is_empty());
}

/// #2: deleting the primary of a pair while links are written: every saved link survives
/// on the remaining side.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn splitting_a_pair_keeps_links_written_meanwhile(pool: PgPool) {
    for _ in 0..5 {
        split_while_writing(&pool).await;
    }
}

async fn split_while_writing(pool: &PgPool) {
    let pool = pool.clone();
    let (a, b) = (database(&pool, "A").await, database(&pool, "B").await);
    let (primary, synced) = pair(&pool, a, b, RelationLimit::None).await;
    let rows: Vec<Id> = futures_rows(&pool, a, 8).await;
    let target = row(&pool, b, "Target").await;
    // Each link saved from the primary side while the primary is being deleted.
    let writes: Vec<_> = rows
        .iter()
        .map(|r| {
            let (pool, primary) = (pool.clone(), primary.clone());
            let values = ids(&[target]);
            let r = *r;
            tokio::spawn(
                async move { links::save_cell(&pool, a, r, &primary, &refs(&values)).await },
            )
        })
        .collect();
    let split = {
        let (pool, primary) = (pool.clone(), primary.clone());
        tokio::spawn(async move { store::delete_property(&pool, a, primary.id).await })
    };
    let mut results = Vec::new();
    for write in writes {
        results.push(write.await);
    }
    split.await.unwrap().unwrap();
    // Every write that answered Saved is still there, from the synced side.
    let saved: Vec<Id> = rows
        .iter()
        .zip(results)
        .filter(|(_, r)| matches!(r.as_ref().unwrap(), Ok(Outcome::Saved)))
        .map(|(row, _)| *row)
        .collect();
    let kept = links_of(&pool).await;
    assert!(!saved.is_empty() || kept.is_empty());
    for row in &saved {
        assert!(
            kept.iter()
                .any(|(p, mine, theirs)| *p == synced.id && *mine == target && theirs == row),
            "the link of {row} was lost: {kept:?}"
        );
    }
}

async fn futures_rows(pool: &PgPool, database: Id, n: usize) -> Vec<Id> {
    let mut rows = Vec::new();
    for i in 0..n {
        rows.push(row(pool, database, &format!("Row {i}")).await);
    }
    rows
}

/// #3: two saves of an empty "one row at most" cell at the same time keep one link.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn one_row_at_most_holds_under_concurrent_saves(pool: PgPool) {
    let (a, t) = (database(&pool, "A").await, database(&pool, "T").await);
    let link = property(&pool, a, "Link", relation(t, RelationLimit::One)).await;
    let targets = [row(&pool, t, "T1").await, row(&pool, t, "T2").await];
    for round in 0..20 {
        let r = row(&pool, a, &format!("Row {round}")).await;
        let save = |target: Id| {
            let (pool, link) = (pool.clone(), link.clone());
            let values = ids(&[target]);
            tokio::spawn(async move { links::save_cell(&pool, a, r, &link, &refs(&values)).await })
        };
        let (x, y) = tokio::join!(save(targets[0]), save(targets[1]));
        x.unwrap().unwrap();
        y.unwrap().unwrap();
        let count = links_of(&pool)
            .await
            .iter()
            .filter(|(_, mine, _)| *mine == r)
            .count();
        assert_eq!(
            count, 1,
            "round {round}: a one-row cell holds {count} links"
        );
    }
}

/// #4: in a same-database pair, ticking the row itself in the primary field and saving the
/// form keeps the new self-link, although the unchanged synced field comes after it.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_row_form_keeps_a_new_self_link(pool: PgPool) {
    let a = database(&pool, "Tasks").await;
    let (primary, synced) = pair(&pool, a, a, RelationLimit::None).await;
    let r = row(&pool, a, "Itself").await;
    // As rendered: nothing linked on either side. The person ticks the row in the primary.
    let fields = vec![(format!("p_{}", primary.id), r.to_string())];
    let outcome = links::save_row_form(
        &pool,
        a,
        r,
        &[primary.clone(), synced],
        &fields,
        None,
        &NumberStyle::ENGLISH,
    )
    .await
    .unwrap();
    assert_eq!(outcome, Outcome::Saved);
    assert_eq!(links_of(&pool).await, vec![(primary.id, r, r)]);
}

/// #5: a row whose synced side holds more links than one write may set still saves its
/// form when that field is unchanged.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_row_with_many_reverse_links_still_saves(pool: PgPool) {
    let (tasks, projects) = (
        database(&pool, "Tasks").await,
        database(&pool, "Projects").await,
    );
    let (primary, synced) = pair(&pool, tasks, projects, RelationLimit::One).await;
    let project = row(&pool, projects, "Big").await;
    let many = futures_rows(&pool, tasks, oxidt_notes_core::MAX_LINKS + 1).await;
    for task in &many {
        let outcome = links::save_cell(&pool, tasks, *task, &primary, &refs(&ids(&[project])))
            .await
            .unwrap();
        assert_eq!(outcome, Outcome::Saved);
    }
    // The project's form shows all 101 ticked and sends them back unchanged.
    let fields: Vec<(String, String)> = many
        .iter()
        .map(|task| (format!("p_{}", synced.id), task.to_string()))
        .collect();
    let outcome = links::save_row_form(
        &pool,
        projects,
        project,
        &[synced],
        &fields,
        None,
        &NumberStyle::ENGLISH,
    )
    .await
    .unwrap();
    assert_eq!(outcome, Outcome::Saved);
    assert_eq!(links_of(&pool).await.len(), many.len());
}

/// #6: A sums B's rollup, which sums C's formula: each level is computed before the level
/// above reads it.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_rollup_of_a_rollup_over_a_formula_reads_computed_values(pool: PgPool) {
    let (a, b, c) = (
        database(&pool, "A").await,
        database(&pool, "B").await,
        database(&pool, "C").await,
    );
    let one = {
        let kind = PropertyKind::parse(PropertyType::Formula, Some(&json!({ "expression": "1" })))
            .unwrap();
        let candidate = Property {
            id: Id::now_v7(),
            name: "One".to_owned(),
            kind,
            position: 0,
        };
        let others = store::properties(&pool, c).await.unwrap();
        let checked = formula::checked(&others, candidate).unwrap();
        property(&pool, c, "One", checked.kind).await
    };
    let b_to_c = property(&pool, b, "Cs", relation(c, RelationLimit::None)).await;
    let rollup = |relation: Id, target: Id| {
        PropertyKind::parse(
            PropertyType::Rollup,
            Some(&json!({
                "relation_property_id": relation,
                "target_property_id": target,
                "function": "sum",
            })),
        )
        .unwrap()
    };
    let b_sum = property(&pool, b, "B sum", rollup(b_to_c.id, one.id)).await;
    let a_to_b = property(&pool, a, "Bs", relation(b, RelationLimit::None)).await;
    let a_sum = property(&pool, a, "A sum", rollup(a_to_b.id, b_sum.id)).await;
    let (ra, rb, rc) = (
        row(&pool, a, "a").await,
        row(&pool, b, "b").await,
        row(&pool, c, "c").await,
    );
    links::save_cell(&pool, b, rb, &b_to_c, &refs(&ids(&[rc])))
        .await
        .unwrap();
    links::save_cell(&pool, a, ra, &a_to_b, &refs(&ids(&[rb])))
        .await
        .unwrap();
    let read = read::read(&pool, a).await.unwrap();
    let value = read.rows[0].values.get(&a_sum.id.to_string()).cloned();
    assert_eq!(
        value.and_then(|v| v.as_f64()),
        Some(1.0),
        "A sum is {:?}",
        read.rows[0].values
    );
}

fn value_of(read: &read::Read, row: Id, property: Id) -> Option<serde_json::Value> {
    read.rows
        .iter()
        .find(|r| r.id == row)
        .and_then(|r| r.values.get(&property.to_string()).cloned())
}

async fn stored(pool: &PgPool, property: Id) -> Vec<(Id, serde_json::Value)> {
    sqlx::query("SELECT row_id, value FROM row_values WHERE property_id = $1 ORDER BY row_id")
        .bind(property)
        .fetch_all(pool)
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect()
}

/// Deleting an option clears the values that used it; a multi-select keeps its other options.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn deleting_an_option_clears_its_values(pool: PgPool) {
    use crate::edits::{self, Edited};
    use oxidt_notes_core::edit::OptionEdit;
    let db = database(&pool, "Tasks").await;
    let options = json!({ "options": [
        { "id": "low", "name": "Low" }, { "id": "high", "name": "High" },
    ]});
    let select = property(
        &pool,
        db,
        "Priority",
        PropertyKind::parse(PropertyType::Select, Some(&options)).unwrap(),
    )
    .await;
    let multi = property(
        &pool,
        db,
        "Tags",
        PropertyKind::parse(PropertyType::MultiSelect, Some(&options)).unwrap(),
    )
    .await;
    let (a, b) = (row(&pool, db, "a").await, row(&pool, db, "b").await);
    for (r, one, many) in [
        (a, "high", json!(["high", "low"])),
        (b, "low", json!(["high"])),
    ] {
        store::set_value(&pool, db, r, select.id, Some(&json!(one)), None)
            .await
            .unwrap();
        store::set_value(&pool, db, r, multi.id, Some(&many), None)
            .await
            .unwrap();
    }
    let delete = || OptionEdit::Delete {
        id: "high".to_owned(),
    };
    assert_eq!(
        edits::edit_options(&pool, db, select.id, delete())
            .await
            .unwrap(),
        (Edited::Saved, 1)
    );
    assert_eq!(stored(&pool, select.id).await, vec![(b, json!("low"))]);
    assert_eq!(
        edits::edit_options(&pool, db, multi.id, delete())
            .await
            .unwrap(),
        (Edited::Saved, 2)
    );
    let left = stored(&pool, multi.id).await;
    assert_eq!(left, vec![(a, json!(["low"]))]);
    let kept = property_of(&pool, db, multi.id).await;
    assert_eq!(kept.kind.options(), vec![("low", "Low")]);
    // A property of another database is not found, and nothing changes.
    let other = database(&pool, "Other").await;
    assert_eq!(
        edits::edit_options(
            &pool,
            other,
            select.id,
            OptionEdit::Delete { id: "low".into() }
        )
        .await
        .unwrap()
        .0,
        Edited::NotFound
    );
    assert_eq!(stored(&pool, select.id).await, vec![(b, json!("low"))]);
}

/// A type change converts every value at once, counts first, and repairs the views.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_type_change_converts_values_and_repairs_views(pool: PgPool) {
    use crate::edits::{self, Edited};
    use oxidt_notes_core::{
        FilterNode, FilterOperator, FilterRule, SortDirection, ViewConfig, ViewSort, ViewType,
    };
    let db = database(&pool, "Tasks").await;
    let options = json!({ "options": [{ "id": "a", "name": "12" }, { "id": "b", "name": "soon" }]});
    let size = property(
        &pool,
        db,
        "Size",
        PropertyKind::parse(PropertyType::Select, Some(&options)).unwrap(),
    )
    .await;
    let rows = futures_rows(&pool, db, 3).await;
    store::set_value(&pool, db, rows[0], size.id, Some(&json!("a")), None)
        .await
        .unwrap();
    store::set_value(&pool, db, rows[1], size.id, Some(&json!("b")), None)
        .await
        .unwrap();
    // A board grouped by it, with a rule and a sort on it.
    let properties = store::properties(&pool, db).await.unwrap();
    let mut config = ViewConfig::for_view(ViewType::Board, &properties);
    config.group_by = Some(size.id);
    config.sorts = vec![ViewSort {
        property_id: size.id,
        direction: SortDirection::Asc,
    }];
    config.filter.children.push(FilterNode::Rule(FilterRule {
        property_id: size.id,
        operator: FilterOperator::Is,
        value: json!(["a"]),
    }));
    let view = store::add_view(&pool, db, "Board", ViewType::Board, &config)
        .await
        .unwrap();
    // The dry run counts and changes nothing.
    let (_, converted, cleared) =
        edits::type_change_counts(&pool, db, size.id, PropertyType::Number)
            .await
            .unwrap()
            .unwrap();
    assert_eq!((converted, cleared), (1, 1));
    assert_eq!(stored(&pool, size.id).await.len(), 2);
    assert_eq!(
        edits::change_type(&pool, db, size.id, PropertyType::Number)
            .await
            .unwrap(),
        Edited::Saved
    );
    assert_eq!(stored(&pool, size.id).await, vec![(rows[0], json!(12.0))]);
    let changed = property_of(&pool, db, size.id).await;
    assert_eq!(changed.kind.property_type(), PropertyType::Number);
    let view = store::views(&pool, db)
        .await
        .unwrap()
        .into_iter()
        .find(|v| v.id == view)
        .unwrap();
    assert!(
        view.config.filter.children.is_empty(),
        "the select rule is dropped"
    );
    assert_eq!(view.config.sorts.len(), 1, "a number still sorts");
    assert_ne!(
        view.config.group_by,
        Some(size.id),
        "a number does not group a board"
    );
    // The title cannot change type.
    let title = store::properties(&pool, db)
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.kind == PropertyKind::Title)
        .unwrap();
    assert!(matches!(
        edits::change_type(&pool, db, title.id, PropertyType::Number)
            .await
            .unwrap(),
        Edited::Refused(_)
    ));
}

/// "One row at most" is refused while a cell links more; the other side comes and goes with
/// the links kept.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_relation_limit_and_its_other_side_change_safely(pool: PgPool) {
    use crate::edits::{self, Edited};
    let (tasks, projects) = (
        database(&pool, "Tasks").await,
        database(&pool, "Projects").await,
    );
    let link = property(
        &pool,
        tasks,
        "Project",
        relation(projects, RelationLimit::None),
    )
    .await;
    let task = row(&pool, tasks, "t").await;
    let (p1, p2) = (
        row(&pool, projects, "p1").await,
        row(&pool, projects, "p2").await,
    );
    links::save_cell(&pool, tasks, task, &link, &refs(&ids(&[p1, p2])))
        .await
        .unwrap();
    assert!(matches!(
        edits::set_relation(&pool, tasks, link.id, RelationLimit::One, false)
            .await
            .unwrap(),
        Edited::Refused(_)
    ));
    assert_eq!(
        edits::set_relation(&pool, tasks, link.id, RelationLimit::None, true)
            .await
            .unwrap(),
        Edited::Saved
    );
    let back = store::properties(&pool, projects)
        .await
        .unwrap()
        .into_iter()
        .find(|p| matches!(p.kind, PropertyKind::Relation(_)))
        .expect("the other side");
    assert_eq!(
        store::row_links(&pool, &back, p1).await.unwrap(),
        vec![task]
    );
    assert_eq!(
        edits::set_relation(&pool, tasks, link.id, RelationLimit::None, false)
            .await
            .unwrap(),
        Edited::Saved
    );
    assert!(
        store::properties(&pool, projects)
            .await
            .unwrap()
            .iter()
            .all(|p| p.id != back.id)
    );
    let link = property_of(&pool, tasks, link.id).await;
    assert_eq!(links_of(&pool).await.len(), 2);
    assert_eq!(
        store::row_links(&pool, &link, task).await.unwrap(),
        vec![p1, p2]
    );
}

/// Formulas store ids, so renaming a property they read keeps them working; a percent typed as
/// 20 is stored as 0.2, which the formula reads.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_formula_survives_a_rename_and_reads_a_percent_as_a_fraction(pool: PgPool) {
    let db = database(&pool, "Grades").await;
    let share = property(
        &pool,
        db,
        "Share",
        PropertyKind::parse(PropertyType::Number, Some(&json!({ "format": "percent" }))).unwrap(),
    )
    .await;
    let double = {
        let kind = PropertyKind::parse(
            PropertyType::Formula,
            Some(&json!({ "expression": "prop(\"Share\") * 2" })),
        )
        .unwrap();
        let candidate = Property {
            id: Id::now_v7(),
            name: "Double".to_owned(),
            kind,
            position: 0,
        };
        let others = store::properties(&pool, db).await.unwrap();
        property(
            &pool,
            db,
            "Double",
            formula::checked(&others, candidate).unwrap().kind,
        )
        .await
    };
    let r = row(&pool, db, "r").await;
    let raw = oxidt_notes_core::value_from_form(&share.kind, &["20"]);
    assert_eq!(raw, json!(0.2));
    store::set_value(&pool, db, r, share.id, Some(&raw), None)
        .await
        .unwrap();
    store::rename_property(&pool, db, share.id, "Portion")
        .await
        .unwrap();
    let read = read::read(&pool, db).await.unwrap();
    assert_eq!(
        value_of(&read, r, double.id).and_then(|v| v.as_f64()),
        Some(0.4)
    );
}

/// A row form whose relation field is refused changes nothing: not the title, not the other
/// fields, not the links.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_refused_row_form_changes_nothing(pool: PgPool) {
    let (a, t) = (database(&pool, "A").await, database(&pool, "T").await);
    let note = property(&pool, a, "Note", PropertyKind::Text).await;
    let link = property(&pool, a, "Link", relation(t, RelationLimit::One)).await;
    let r = row(&pool, a, "Before").await;
    store::set_value(&pool, a, r, note.id, Some(&json!("old")), None)
        .await
        .unwrap();
    let (t1, t2) = (row(&pool, t, "t1").await, row(&pool, t, "t2").await);
    let fields = vec![
        ("title".to_owned(), "After".to_owned()),
        (format!("p_{}", note.id), "new".to_owned()),
        (format!("p_{}", link.id), t1.to_string()),
        (format!("p_{}", link.id), t2.to_string()),
    ];
    let properties = store::properties(&pool, a).await.unwrap();
    let outcome = links::save_row_form(
        &pool,
        a,
        r,
        &properties,
        &fields,
        None,
        &NumberStyle::ENGLISH,
    )
    .await
    .unwrap();
    assert!(matches!(outcome, Outcome::Refused(_)), "{outcome:?}");
    let read = read::read(&pool, a).await.unwrap();
    let saved = read.rows.iter().find(|row| row.id == r).unwrap();
    assert_eq!(saved.title, "Before");
    assert_eq!(saved.values.get(&note.id.to_string()), Some(&json!("old")));
    assert!(links_of(&pool).await.is_empty());
}

/// A row has a body, like a page; `has_content` says whether it has one, and a body for a
/// row of another database writes nothing.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_row_has_a_body(pool: PgPool) {
    let (a, b) = (database(&pool, "A").await, database(&pool, "B").await);
    let r = row(&pool, a, "r").await;
    assert_eq!(
        store::row_body(&pool, a, r).await.unwrap().as_deref(),
        Some("")
    );
    assert!(
        store::set_row_body(&pool, a, r, "# Notes\n\nText", None, None)
            .await
            .unwrap()
            == store::CellWrite::Saved {
                base: oxidt_notes_core::value_tag(Some(&json!("# Notes\n\nText")))
            }
    );
    assert_eq!(
        store::set_row_body(&pool, b, r, "lost", None, None)
            .await
            .unwrap(),
        store::CellWrite::Missing
    );
    assert_eq!(
        store::row_body(&pool, a, r).await.unwrap().as_deref(),
        Some("# Notes\n\nText")
    );
    let rows = store::rows(&pool, a).await.unwrap();
    assert!(rows.iter().find(|row| row.id == r).unwrap().has_content);
    assert!(store::row_body(&pool, b, r).await.unwrap().is_none());
}

/// A property or a view whose stored type or config this app cannot read leaves the rest of the
/// database readable: the property is listed apart with the reason, its values stay stored, a
/// formula that reads it is broken as if it were deleted, and it can still be deleted. Reading
/// changes nothing that is stored.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn an_unreadable_property_or_view_leaves_the_database_readable(pool: PgPool) {
    let (a, b) = (database(&pool, "A").await, database(&pool, "B").await);
    let size = property(&pool, a, "Size", PropertyKind::Text).await;
    let double = {
        let kind = PropertyKind::parse(
            PropertyType::Formula,
            Some(&json!({ "expression": "prop(\"Size\")" })),
        )
        .unwrap();
        let candidate = Property {
            id: Id::now_v7(),
            name: "Double".to_owned(),
            kind,
            position: 0,
        };
        let others = store::properties(&pool, a).await.unwrap();
        let checked = formula::checked(&others, candidate).unwrap();
        property(&pool, a, "Double", checked.kind).await
    };
    let r = row(&pool, a, "r").await;
    sqlx::query("INSERT INTO row_values (row_id, property_id, value) VALUES ($1, $2, '\"big\"')")
        .bind(r)
        .bind(size.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE properties SET type = 'bogus' WHERE id = $1")
        .bind(size.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE views SET config = '{\"later\": 1}' WHERE database_id = $1")
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();

    let (properties, unreadable) = store::properties_read(&pool, a).await.unwrap();
    assert!(properties.iter().all(|p| p.id != size.id));
    assert_eq!(unreadable.len(), 1);
    assert_eq!(unreadable[0].id, size.id);
    assert_eq!(
        unreadable[0].reason,
        "Its type \"bogus\" is not one this app knows."
    );
    // Every page reads every database's properties: one unreadable property breaks none.
    assert!(store::all_properties(&pool).await.unwrap().contains_key(&b));
    let read = read::read(&pool, a).await.unwrap();
    let stored = &read.rows[0].values;
    assert_eq!(stored.get(&size.id.to_string()), Some(&json!("big")));
    // The formula reads as broken, the way the page marks a deleted dependency.
    let PropertyKind::Formula(config) = &double.kind else {
        unreachable!()
    };
    let scope = formula::FillScope {
        tz: "UTC",
        people: &std::collections::HashMap::new(),
        pages: &std::collections::BTreeMap::new(),
    };
    let preview = formula::preview(
        &read.properties,
        Some(double.id),
        &config.expression,
        &mut [],
        &scope,
    );
    assert!(preview.error.is_some());
    let (views, broken) = store::views_read(&pool, a).await.unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(
        broken.get(&views[0].id).map(String::as_str),
        Some("Its settings could not be read; it shows the default settings until it is changed.")
    );
    // Nothing was rewritten by reading.
    let config: serde_json::Value = sqlx::query("SELECT config FROM views WHERE database_id = $1")
        .bind(a)
        .fetch_one(&pool)
        .await
        .unwrap()
        .get("config");
    assert_eq!(config, json!({ "later": 1 }));
    // Editing another property leaves the unreadable view alone; editing the unreadable
    // property finds nothing to edit.
    let hours = property(&pool, a, "Hours", PropertyKind::Number(Default::default())).await;
    let edited = crate::edits::set_config(&pool, a, hours.id, &hours.kind)
        .await
        .unwrap();
    assert!(matches!(edited, crate::edits::Edited::Saved));
    let config: serde_json::Value = sqlx::query("SELECT config FROM views WHERE database_id = $1")
        .bind(a)
        .fetch_one(&pool)
        .await
        .unwrap()
        .get("config");
    assert_eq!(config, json!({ "later": 1 }));
    let edited = crate::edits::set_config(&pool, a, size.id, &PropertyKind::Text)
        .await
        .unwrap();
    assert!(matches!(edited, crate::edits::Edited::NotFound));

    store::delete_property(&pool, a, size.id).await.unwrap();
    let (_, unreadable) = store::properties_read(&pool, a).await.unwrap();
    assert!(unreadable.is_empty());
}

/// A field's save names the value its editor showed (`value_tag`): another field saved
/// meanwhile never blocks it, one's own consecutive saves never go stale, and a value changed
/// underneath is refused without writing, answering the current tag so a second save replaces
/// it knowingly. The title and the body follow the same rule.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_field_save_is_refused_only_when_that_field_changed_underneath(pool: PgPool) {
    use oxidt_notes_core::value_tag;
    use store::CellWrite;
    let db = database(&pool, "D").await;
    let a = property(&pool, db, "A", PropertyKind::Text).await;
    let b = property(&pool, db, "B", PropertyKind::Text).await;
    let r = row(&pool, db, "r").await;
    let empty = value_tag(None);
    let saved = |write: CellWrite| match write {
        CellWrite::Saved { base } => base,
        other => panic!("{other:?}"),
    };
    // Two people open the row; each saves a different field.
    let one = saved(
        store::set_value(&pool, db, r, a.id, Some(&json!("x")), Some(&empty))
            .await
            .unwrap(),
    );
    assert_eq!(one, value_tag(Some(&json!("x"))));
    saved(
        store::set_value(&pool, db, r, b.id, Some(&json!("y")), Some(&empty))
            .await
            .unwrap(),
    );
    // One person's next save of the same field, with the tag the last answer gave.
    let one = saved(
        store::set_value(&pool, db, r, a.id, Some(&json!("x2")), Some(&one))
            .await
            .unwrap(),
    );
    // The other person, still at the empty value, is refused and told the current tag.
    let stale = store::set_value(&pool, db, r, a.id, Some(&json!("z")), Some(&empty))
        .await
        .unwrap();
    assert_eq!(
        stale,
        CellWrite::Changed {
            base: one.clone(),
            current: Some(json!("x2"))
        }
    );
    let rows = store::rows(&pool, db).await.unwrap();
    assert_eq!(rows[0].values[&a.id.to_string()], json!("x2"));
    // Writing the value that is stored now loses nothing: it saves, whatever the tag.
    let same = store::set_value(&pool, db, r, a.id, Some(&json!("x2")), Some(&empty))
        .await
        .unwrap();
    assert_eq!(same, CellWrite::Saved { base: one.clone() });
    // Saving again with that tag replaces it knowingly; no tag at all is not checked.
    saved(
        store::set_value(&pool, db, r, a.id, Some(&json!("z")), Some(&one))
            .await
            .unwrap(),
    );
    saved(
        store::set_value(&pool, db, r, a.id, None, None)
            .await
            .unwrap(),
    );
    // Title and body.
    let title = value_tag(Some(&json!("r")));
    let next = saved(
        store::set_row_title(&pool, db, r, "r2", Some(&title))
            .await
            .unwrap(),
    );
    assert!(matches!(
        store::set_row_title(&pool, db, r, "r3", Some(&title))
            .await
            .unwrap(),
        CellWrite::Changed { .. }
    ));
    saved(
        store::set_row_title(&pool, db, r, "r3", Some(&next))
            .await
            .unwrap(),
    );
    let body = value_tag(Some(&json!("")));
    saved(
        store::set_row_body(&pool, db, r, "# One", Some(&body), None)
            .await
            .unwrap(),
    );
    assert!(matches!(
        store::set_row_body(&pool, db, r, "# Two", Some(&body), None)
            .await
            .unwrap(),
        CellWrite::Changed { .. }
    ));
    assert_eq!(
        store::row_body(&pool, db, r).await.unwrap().as_deref(),
        Some("# One")
    );
    // A row of another database is missing, whatever the tag.
    let other = database(&pool, "E").await;
    assert_eq!(
        store::set_value(&pool, other, r, a.id, None, None)
            .await
            .unwrap(),
        CellWrite::Missing
    );
}

/// A link written from one side of a two-way relation changes what the rows on the other side
/// show, so their revisions move: a stale write there is refused instead of undoing it. A
/// one-way relation's targets show nothing, and keep theirs.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_link_moves_the_revision_of_the_rows_on_the_other_side(pool: PgPool) {
    let (a, b) = (database(&pool, "A").await, database(&pool, "B").await);
    let (primary, _) = pair(&pool, a, b, RelationLimit::None).await;
    let one_way = property(&pool, a, "Plain", relation(b, RelationLimit::None)).await;
    let (ra, rb, rc) = (
        row(&pool, a, "a").await,
        row(&pool, b, "b").await,
        row(&pool, b, "c").await,
    );
    let revision = |id: Id| {
        let pool = pool.clone();
        async move {
            let rows = store::rows(&pool, b).await.unwrap();
            rows.into_iter().find(|row| row.id == id).unwrap().version
        }
    };
    let (b0, c0) = (revision(rb).await, revision(rc).await);
    store::set_links(&pool, a, ra, primary.id, &[rb])
        .await
        .unwrap();
    assert!(revision(rb).await > b0, "linked");
    assert_eq!(revision(rc).await, c0);
    let b1 = revision(rb).await;
    store::set_links(&pool, a, ra, primary.id, &[rc])
        .await
        .unwrap();
    assert!(revision(rb).await > b1, "unlinked");
    assert!(revision(rc).await > c0, "linked instead");
    let c1 = revision(rc).await;
    store::set_links(&pool, a, ra, one_way.id, &[rc])
        .await
        .unwrap();
    assert_eq!(revision(rc).await, c1, "one-way");
}

/// A page's title and body are guarded as a row's are: a save naming what its editor showed is
/// refused, with the current value, when someone else changed it meanwhile.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_page_title_or_body_changed_underneath_is_not_overwritten(pool: PgPool) {
    use oxidt_notes_core::value_tag;
    use store::CellWrite;
    let page = store::create_page(&pool, None).await.unwrap();
    let shown = value_tag(Some(&json!("")));
    let saved = store::set_page_title(&pool, page, "Mine", Some(&shown))
        .await
        .unwrap();
    assert_eq!(
        saved,
        CellWrite::Saved {
            base: value_tag(Some(&json!("Mine")))
        }
    );
    let stale = store::set_page_title(&pool, page, "Theirs", Some(&shown))
        .await
        .unwrap();
    assert_eq!(
        stale,
        CellWrite::Changed {
            base: value_tag(Some(&json!("Mine"))),
            current: Some(json!("Mine"))
        }
    );
    store::set_page_body(&pool, page, "# One", Some(&shown), None)
        .await
        .unwrap();
    let stale = store::set_page_body(&pool, page, "# Two", Some(&shown), None)
        .await
        .unwrap();
    assert!(matches!(stale, CellWrite::Changed { current: Some(ref body), .. } if body == "# One"));
    assert_eq!(
        store::page(&pool, page).await.unwrap().unwrap().body,
        "# One"
    );
    assert_eq!(
        store::set_page_body(&pool, oxidt_notes_core::Id::now_v7(), "x", None, None)
            .await
            .unwrap(),
        CellWrite::Missing
    );
}

/// Every write to a page or row records a version: one actor's saves within five minutes
/// fold into one, another actor starts a new one, a restore adds a version and gives the old
/// content back, and only the newest `KEPT_VERSIONS` stay.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn pages_and_rows_keep_a_bounded_history(pool: PgPool) {
    use oxidt_notes_core::history::{KEPT_VERSIONS, VersionKind};
    // A page: title and body saved by "You" fold into one version.
    let page = store::create_page(&pool, None).await.unwrap();
    store::set_page_title(&pool, page, "Plan", None)
        .await
        .unwrap();
    store::set_page_body(&pool, page, "First", None, None)
        .await
        .unwrap();
    let versions = store::versions(&pool, page).await.unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].actor, "You");
    let first = versions[0].id;
    // An agent's save starts its own version.
    crate::actor::scope("Agent", async {
        store::set_page_body(&pool, page, "Second", None, None)
            .await
            .unwrap();
    })
    .await;
    let versions = store::versions(&pool, page).await.unwrap();
    assert_eq!((versions.len(), versions[0].actor.as_str()), (2, "Agent"));
    // Restoring the first adds a version and brings its content back.
    assert!(store::restore_page(&pool, page, first).await.unwrap());
    let versions = store::versions(&pool, page).await.unwrap();
    assert_eq!(versions.len(), 3);
    assert_eq!(versions[0].kind, VersionKind::Restore);
    assert_eq!(
        store::page(&pool, page).await.unwrap().unwrap().body,
        "First"
    );

    // A row: cells, title and body fold into one version; a restore follows today's schema.
    let db = database(&pool, "D").await;
    let hours = property(&pool, db, "Hours", PropertyKind::Number(Default::default())).await;
    let note = property(&pool, db, "Note", PropertyKind::Text).await;
    let gone = property(&pool, db, "Gone", PropertyKind::Text).await;
    let r = row(&pool, db, "r").await;
    store::set_value(&pool, db, r, hours.id, Some(&json!(12)), None)
        .await
        .unwrap();
    store::set_value(&pool, db, r, gone.id, Some(&json!("old")), None)
        .await
        .unwrap();
    store::set_row_body(&pool, db, r, "# Then", None, None)
        .await
        .unwrap();
    let versions = store::versions(&pool, r).await.unwrap();
    assert_eq!(versions.len(), 1);
    let then = versions[0].id;
    let old = store::version(&pool, r, then).await.unwrap().unwrap();
    let snapshot = old.snapshot.unwrap();
    assert_eq!(snapshot.values.len(), 2);
    assert_eq!(snapshot.body, "# Then");
    // Later: values change, Gone is deleted.
    crate::actor::scope("Agent", async {
        store::set_value(&pool, db, r, hours.id, Some(&json!(30)), None)
            .await
            .unwrap();
        store::set_value(&pool, db, r, note.id, Some(&json!("new")), None)
            .await
            .unwrap();
        store::set_row_body(&pool, db, r, "# Now", None, None)
            .await
            .unwrap();
    })
    .await;
    store::delete_property(&pool, db, gone.id).await.unwrap();
    let skipped = store::restore_row(&pool, db, r, then)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(skipped, ["1 property it had was deleted since."]);
    let now = store::rows(&pool, db).await.unwrap().remove(0);
    assert_eq!(now.values.get(&hours.id.to_string()), Some(&json!(12.0)));
    assert_eq!(now.values.get(&note.id.to_string()), None);
    assert_eq!(
        store::row_body(&pool, db, r).await.unwrap().as_deref(),
        Some("# Then")
    );
    assert_eq!(
        store::versions(&pool, r).await.unwrap()[0].kind,
        VersionKind::Restore
    );
    // Bounded: restores never fold, so they show the cap.
    for _ in 0..KEPT_VERSIONS {
        store::restore_page(&pool, page, first).await.unwrap();
    }
    assert_eq!(
        store::versions(&pool, page).await.unwrap().len(),
        KEPT_VERSIONS
    );
}

/// Two writers editing one body from the same text: changes to different lines both stay, the
/// second save is merged and recorded as that writer's version; changes to the same line still
/// conflict, and the losing text stays in the history. Titles are never merged.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn two_writers_on_different_lines_both_keep_theirs(pool: PgPool) {
    use oxidt_notes_core::{history::VersionKind, value_tag};
    use store::CellWrite;
    let tag = |text: &str| value_tag(Some(&json!(text)));
    let start = "one\ntwo\nthree\nfour\nfive\n";
    let page = store::create_page(&pool, None).await.unwrap();
    store::set_page_body(&pool, page, start, None, None)
        .await
        .unwrap();

    // Ana changes line 1, Ben line 5, both from `start`.
    let ana = "ONE by Ana\ntwo\nthree\nfour\nfive\n";
    let saved = crate::actor::scope("Ana", async {
        store::set_page_body(&pool, page, ana, Some(&tag(start)), Some(start))
            .await
            .unwrap()
    })
    .await;
    assert_eq!(saved, CellWrite::Saved { base: tag(ana) });
    let both = "ONE by Ana\ntwo\nthree\nfour\nFIVE by Ben\n";
    let merged = crate::actor::scope("Ben", async {
        store::set_page_body(
            &pool,
            page,
            "one\ntwo\nthree\nfour\nFIVE by Ben\n",
            Some(&tag(start)),
            Some(start),
        )
        .await
        .unwrap()
    })
    .await;
    assert_eq!(
        merged,
        CellWrite::Merged {
            base: tag(both),
            text: both.to_owned()
        }
    );
    assert_eq!(store::page(&pool, page).await.unwrap().unwrap().body, both);
    let versions = store::versions(&pool, page).await.unwrap();
    assert_eq!(
        (versions[0].actor.as_str(), versions[0].kind),
        ("Ben", VersionKind::Edit)
    );
    assert!(versions.iter().all(|v| v.kind != VersionKind::Conflict));

    // Without the text it started from, a stale save is refused as before.
    let refused = store::set_page_body(&pool, page, "x\n", Some(&tag(start)), None)
        .await
        .unwrap();
    assert!(matches!(refused, CellWrite::Changed { .. }));

    // Both change line 3 from `both`: Ana's lands, Ben's conflicts and goes to the history.
    let ana = "ONE by Ana\ntwo\nTHREE by Ana\nfour\nFIVE by Ben\n";
    let ben = "ONE by Ana\ntwo\nTHREE by Ben\nfour\nFIVE by Ben\n";
    crate::actor::scope("Ana", async {
        store::set_page_body(&pool, page, ana, Some(&tag(both)), Some(both))
            .await
            .unwrap()
    })
    .await;
    let clash = crate::actor::scope("Ben", async {
        store::set_page_body(&pool, page, ben, Some(&tag(both)), Some(both))
            .await
            .unwrap()
    })
    .await;
    assert!(matches!(clash, CellWrite::Changed { current: Some(ref now), .. } if now == ana));
    assert_eq!(store::page(&pool, page).await.unwrap().unwrap().body, ana);
    let versions = store::versions(&pool, page).await.unwrap();
    let copy = versions
        .iter()
        .find(|v| v.kind == VersionKind::Conflict)
        .unwrap();
    let copy = store::version(&pool, page, copy.id).await.unwrap().unwrap();
    assert_eq!(copy.body, ben);

    // A row's body merges the same way; its title does not.
    let db = database(&pool, "D").await;
    let r = row(&pool, db, "Brief").await;
    store::set_row_body(&pool, db, r, start, None, None)
        .await
        .unwrap();
    let first = "ONE\ntwo\nthree\nfour\nfive\n";
    store::set_row_body(&pool, db, r, first, Some(&tag(start)), Some(start))
        .await
        .unwrap();
    let merged = store::set_row_body(
        &pool,
        db,
        r,
        "one\ntwo\nthree\nfour\nfive\nsix\n",
        Some(&tag(start)),
        Some(start),
    )
    .await
    .unwrap();
    let rows_both = format!("{first}six\n");
    assert_eq!(
        merged,
        CellWrite::Merged {
            base: tag(&rows_both),
            text: rows_both.clone()
        }
    );
    assert_eq!(
        store::row_body(&pool, db, r).await.unwrap().as_deref(),
        Some(rows_both.as_str())
    );
    let renamed = store::set_row_title(&pool, db, r, "Brief 2", Some(&tag("Old")))
        .await
        .unwrap();
    assert!(matches!(renamed, CellWrite::Changed { .. }));
}

/// A title or body save refused because someone else changed it keeps the refused text as a
/// conflict copy in the history, so no choice in the conflict loses writing; trying again with
/// the same text keeps one copy.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_losing_title_or_body_stays_in_the_history(pool: PgPool) {
    use oxidt_notes_core::{history::VersionKind, value_tag};
    let page = store::create_page(&pool, None).await.unwrap();
    let shown = value_tag(Some(&json!("")));
    store::set_page_body(&pool, page, "Theirs", None, None)
        .await
        .unwrap();
    for _ in 0..2 {
        let refused = store::set_page_body(&pool, page, "Mine", Some(&shown), None)
            .await
            .unwrap();
        assert!(matches!(refused, store::CellWrite::Changed { .. }));
    }
    let versions = store::versions(&pool, page).await.unwrap();
    let copies: Vec<_> = versions
        .iter()
        .filter(|v| v.kind == VersionKind::Conflict)
        .collect();
    assert_eq!(copies.len(), 1);
    let copy = store::version(&pool, page, copies[0].id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(copy.body, "Mine");
    assert_eq!(
        store::page(&pool, page).await.unwrap().unwrap().body,
        "Theirs"
    );
    // A row's title: the copy holds the refused title with the row as it is.
    let db = database(&pool, "D").await;
    let r = row(&pool, db, "Theirs").await;
    let refused = store::set_row_title(&pool, db, r, "Mine", Some(&value_tag(Some(&json!("Old")))))
        .await
        .unwrap();
    assert!(matches!(refused, store::CellWrite::Changed { .. }));
    let versions = store::versions(&pool, r).await.unwrap();
    let copy = versions
        .iter()
        .find(|v| v.kind == VersionKind::Conflict)
        .unwrap();
    let copy = store::version(&pool, r, copy.id).await.unwrap().unwrap();
    assert_eq!(copy.title, "Mine");
}

/// Trash: a delete moves a node (and a page's active descendants) to the trash as one batch,
/// and no ordinary read sees it: the tree, pages, databases, rows, row text and body, relation
/// targets and links, every database's properties, the database list. Restore and purge act
/// on the exact batch; something trashed earlier keeps its own; a root whose parent is gone or
/// trashed restores at the top level; a row waits for its database. Links to a trashed row are
/// hidden, kept through edits of the other side, and back on restore.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn trashed_things_are_not_seen_by_ordinary_reads(pool: PgPool) {
    let (a, b) = (database(&pool, "A").await, database(&pool, "B").await);
    let (link, _) = pair(&pool, a, b, RelationLimit::None).await;
    let a1 = row(&pool, a, "a1").await;
    let (b1, b2, b3) = (
        row(&pool, b, "b1").await,
        row(&pool, b, "b2").await,
        row(&pool, b, "b3").await,
    );
    store::set_links(&pool, a, a1, link.id, &[b1, b2])
        .await
        .unwrap();
    let linked = |pool: PgPool| async move {
        let properties = store::properties(&pool, a).await.unwrap();
        let mut rows = store::rows(&pool, a).await.unwrap();
        store::fill_relations(&pool, &properties, &mut rows)
            .await
            .unwrap();
        rows[0]
            .values
            .get(&link.id.to_string())
            .cloned()
            .unwrap_or_default()
    };

    // A row.
    assert!(store::trash(&pool, b1).await.unwrap());
    assert!(
        store::rows(&pool, b)
            .await
            .unwrap()
            .iter()
            .all(|r| r.id != b1),
        "rows"
    );
    assert!(
        store::row_text(&pool, b1).await.unwrap().is_none(),
        "row_text"
    );
    assert!(
        store::row_body(&pool, b, b1).await.unwrap().is_none(),
        "row_body"
    );
    assert_eq!(linked(pool.clone()).await, json!([b2.to_string()]), "links");
    assert_eq!(store::row_link_count(&pool, b2).await.unwrap(), 1);
    // Editing the other side keeps the hidden link.
    store::set_links(&pool, a, a1, link.id, &[b2, b3])
        .await
        .unwrap();
    // Writes to a trashed row find nothing.
    assert_eq!(
        store::set_row_title(&pool, b, b1, "x", None).await.unwrap(),
        store::CellWrite::Missing
    );
    let listed = store::trash_list(&pool).await.unwrap();
    assert_eq!(listed.iter().map(|t| t.id).collect::<Vec<_>>(), [b1]);
    assert_eq!(
        store::restore_trash(&pool, b1).await.unwrap(),
        store::Restored::Back { top_level: false }
    );
    let links = linked(pool.clone()).await;
    assert_eq!(
        links.as_array().unwrap().len(),
        3,
        "the link is back: {links}"
    );

    // Pages and databases: a batch with its active descendants; an earlier trash keeps its own.
    let p = store::create_page(&pool, None).await.unwrap();
    let q = store::create_page(&pool, Some(p)).await.unwrap();
    let d = store::create_database(&pool, "D", Some(p)).await.unwrap();
    assert!(store::trash(&pool, q).await.unwrap());
    assert!(store::trash(&pool, p).await.unwrap());
    let tree = store::tree(&pool).await.unwrap();
    assert!(tree.iter().all(|n| ![p, q, d].contains(&n.id)), "tree");
    assert!(store::page(&pool, p).await.unwrap().is_none(), "page");
    assert!(
        store::database(&pool, d).await.unwrap().is_none(),
        "database"
    );
    assert!(
        store::database_names(&pool)
            .await
            .unwrap()
            .iter()
            .all(|(id, _)| *id != d),
        "names"
    );
    assert!(
        !store::all_properties(&pool).await.unwrap().contains_key(&d),
        "all_properties"
    );
    let listed = store::trash_list(&pool).await.unwrap();
    let roots: Vec<Id> = listed.iter().map(|t| t.id).collect();
    assert_eq!(roots, [p, q], "only roots, newest first");
    assert_eq!(listed[0].inside, 1);
    // Q's parent is trashed: it comes back at the top level, and says so.
    assert_eq!(
        store::restore_trash(&pool, q).await.unwrap(),
        store::Restored::Back { top_level: true }
    );
    assert_eq!(store::page(&pool, q).await.unwrap().unwrap().parent, None);
    assert_eq!(
        store::restore_trash(&pool, p).await.unwrap(),
        store::Restored::Back { top_level: false }
    );
    assert!(store::database(&pool, d).await.unwrap().is_some());

    // A row waits for its trashed database.
    assert!(store::trash(&pool, b2).await.unwrap());
    assert!(store::trash(&pool, b).await.unwrap());
    assert!(!store::all_properties(&pool).await.unwrap().contains_key(&b));
    assert!(matches!(
        store::restore_trash(&pool, b2).await.unwrap(),
        store::Restored::Blocked(_)
    ));
    assert_eq!(
        store::restore_trash(&pool, b).await.unwrap(),
        store::Restored::Back { top_level: false }
    );

    // Purge removes exactly the batch, with its history.
    store::set_page_title(&pool, q, "Q", None).await.unwrap();
    assert!(store::trash(&pool, p).await.unwrap());
    assert!(store::purge_trash(&pool, p).await.unwrap());
    assert!(
        store::trash_list(&pool)
            .await
            .unwrap()
            .iter()
            .all(|t| t.id != p)
    );
    assert!(
        store::page(&pool, q).await.unwrap().is_some(),
        "Q was not in the batch"
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM pages WHERE id = $1")
        .bind(p)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert!(
        !store::purge_trash(&pool, q).await.unwrap(),
        "only trashed things purge"
    );
}

/// Trash: `read::read` (the database page and the agent's query) leaves trashed rows out of
/// links, rollup inputs, related pages and the relation pickers, and reads a trashed target
/// database as empty.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_database_read_leaves_trashed_rows_out(pool: PgPool) {
    let (a, b) = (database(&pool, "A").await, database(&pool, "B").await);
    let link = property(&pool, a, "Bs", relation(b, RelationLimit::None)).await;
    let count = PropertyKind::parse(
        PropertyType::Rollup,
        Some(&json!({
            "relation_property_id": link.id,
            "target_property_id": store::properties(&pool, b).await.unwrap()[0].id,
            "function": "count_all",
        })),
    )
    .unwrap();
    let count = property(&pool, a, "Count", count).await;
    let a1 = row(&pool, a, "a1").await;
    let (b1, b2) = (row(&pool, b, "b1").await, row(&pool, b, "b2").await);
    links::save_cell(&pool, a, a1, &link, &refs(&ids(&[b1, b2])))
        .await
        .unwrap();
    let counted = |read: &read::Read| value_of(read, a1, count.id).and_then(|v| v.as_f64());

    let before = read::read(&pool, a).await.unwrap();
    assert_eq!(counted(&before), Some(2.0));

    store::trash(&pool, b1).await.unwrap();
    let read = read::read(&pool, a).await.unwrap();
    assert_eq!(
        value_of(&read, a1, link.id),
        Some(json!([b2.to_string()])),
        "links"
    );
    assert_eq!(counted(&read), Some(1.0), "rollup inputs");
    assert!(
        !read.related_pages.contains_key(&b1.to_string()),
        "related pages"
    );
    let picker: Vec<Id> = read.link_options[&b].iter().map(|(id, _)| *id).collect();
    assert_eq!(picker, [b2], "relation picker");

    store::trash(&pool, b).await.unwrap();
    let read = read::read(&pool, a).await.unwrap();
    assert!(
        !read.link_options.contains_key(&b),
        "no picker for a trashed database"
    );
    assert!(
        value_of(&read, a1, link.id).is_none_or(|v| v == json!([])),
        "no links into a trashed database"
    );
    assert!(
        counted(&read).is_none_or(|n| n == 0.0),
        "{:?}",
        counted(&read)
    );

    store::restore_trash(&pool, b).await.unwrap();
    store::restore_trash(&pool, b1).await.unwrap();
    assert_eq!(
        counted(&read::read(&pool, a).await.unwrap()),
        Some(2.0),
        "back on restore"
    );
}

/// `[[links]]`: what can be linked to leaves the trash out, so a link to a trashed page reads
/// as the literal text; "Linked from" finds the pages and rows that link here, by id or title.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn links_resolve_to_what_is_not_trashed_and_know_where_they_come_from(pool: PgPool) {
    use oxidt_notes_core::page_links::{resolve, shown};
    let plan = store::create_page(&pool, None).await.unwrap();
    store::set_page_title(&pool, plan, "Plan", None)
        .await
        .unwrap();
    let notes = store::create_page(&pool, None).await.unwrap();
    let db = database(&pool, "Tasks").await;
    let task = row(&pool, db, "Brief").await;
    store::set_page_body(
        &pool,
        notes,
        &format!("See [[Plan]] and [[{task}|the brief]]."),
        None,
        None,
    )
    .await
    .unwrap();
    store::set_row_body(
        &pool,
        db,
        task,
        &format!("Back to [[{plan}]], `[[Notes]]`"),
        None,
        None,
    )
    .await
    .unwrap();

    let all = wiki::linkables(&pool).await.unwrap();
    assert_eq!(resolve("plan", Some(notes), &all).map(|i| i.id), Some(plan));
    assert_eq!(
        shown("[[Plan]] [[Gone]]", Some(notes), &all, wiki::href),
        format!("[Plan](/p/{plan}) [[Gone]]")
    );
    assert_eq!(
        wiki::href(all.iter().find(|i| i.id == task).unwrap()),
        format!("/db/{db}?row={task}")
    );
    let from = |id: Id| {
        let (pool, all) = (pool.clone(), all.clone());
        async move {
            wiki::linked_from(&pool, &all, id)
                .await
                .unwrap()
                .iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(from(plan).await, [notes, task], "by title and by id");
    assert_eq!(from(task).await, [notes]);
    assert!(from(notes).await.is_empty(), "code is not a link");
    let links = wiki::resolved(&format!("[[Plan]] [[{task}]] [[Gone]]"), notes, &all);
    assert_eq!(links.len(), 2);
    assert_eq!(links[1]["title"], json!("Brief"));

    // A renamed target keeps links by id; one in the trash is no target and links nowhere.
    store::set_page_title(&pool, plan, "Plan v2", None)
        .await
        .unwrap();
    store::trash(&pool, task).await.unwrap();
    let all = wiki::linkables(&pool).await.unwrap();
    assert!(resolve(&task.to_string(), Some(notes), &all).is_none());
    assert!(
        resolve("Plan", Some(notes), &all).is_none(),
        "a title link follows the title"
    );
    assert_eq!(
        resolve(&plan.to_string(), Some(notes), &all).unwrap().title,
        "Plan v2"
    );
    assert!(
        wiki::linked_from(&pool, &all, plan)
            .await
            .unwrap()
            .is_empty(),
        "the row is trashed"
    );
}

/// A move to the trash says what went: the notice is the only confirmation for a row, an empty
/// page or an empty database.
#[test]
fn a_move_to_the_trash_says_what_went() {
    use crate::actions::moved_words;
    assert_eq!(
        moved_words(&str::to_owned, "Brief", 0, None),
        "Moved “Brief” to the trash."
    );
    assert_eq!(
        moved_words(&str::to_owned, " ", 0, None),
        "Moved “Untitled” to the trash."
    );
    assert_eq!(
        moved_words(&str::to_owned, "Plan", 1, None),
        "Moved “Plan” and the page or database inside it to the trash."
    );
    assert_eq!(
        moved_words(&str::to_owned, "Plan", 3, None),
        "Moved “Plan” and the 3 pages and databases inside it to the trash."
    );
    assert_eq!(
        moved_words(&str::to_owned, "Tasks", 0, Some(0)),
        "Moved “Tasks” to the trash."
    );
    assert_eq!(
        moved_words(&str::to_owned, "Tasks", 0, Some(1)),
        "Moved “Tasks” and its row to the trash."
    );
    assert_eq!(
        moved_words(&str::to_owned, "Tasks", 0, Some(12)),
        "Moved “Tasks” and its 12 rows to the trash."
    );
}

/// A reference to a page (the demo's stand-in for an app's own things): stored as the page's
/// id, read back as its current title with its address, offered in the picker; a page in the
/// trash reads as missing, and the stored id stays for a restore.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_reference_points_at_a_page_and_hides_one_in_the_trash(pool: PgPool) {
    use oxidt_notes_core::{CellDisplay, ReferenceConfig, cell_display};
    use std::collections::HashMap;
    let page = store::create_page(&pool, None).await.unwrap();
    store::set_page_title(&pool, page, "Launch plan", None)
        .await
        .unwrap();
    let db = database(&pool, "Tasks").await;
    let refers = property(
        &pool,
        db,
        "Plan",
        PropertyKind::Reference(ReferenceConfig {
            target: "page".to_owned(),
            limit: RelationLimit::One,
        }),
    )
    .await;
    let task = row(&pool, db, "Brief").await;
    store::set_value(
        &pool,
        db,
        task,
        refers.id,
        Some(&json!([page.to_string()])),
        None,
    )
    .await
    .unwrap();
    let shown = |read: &read::Read| {
        let row = read.rows.iter().find(|r| r.id == task).unwrap();
        cell_display(
            &refers,
            row,
            &HashMap::new(),
            &read.related_pages,
            &HashMap::new(),
        )
    };
    let read = read::read(&pool, db).await.unwrap();
    assert_eq!(shown(&read), CellDisplay::Text("Launch plan".to_owned()));
    assert_eq!(
        read.related_pages[&page.to_string()].href.as_deref(),
        Some(format!("/p/{page}").as_str())
    );
    assert!(
        read.link_options[&refers.id]
            .iter()
            .any(|(id, _)| *id == page),
        "picker"
    );

    store::trash(&pool, page).await.unwrap();
    let read = read::read(&pool, db).await.unwrap();
    assert_eq!(
        shown(&read),
        CellDisplay::Empty,
        "a trashed target reads as missing"
    );
    store::restore_trash(&pool, page).await.unwrap();
    let read = read::read(&pool, db).await.unwrap();
    assert_eq!(
        shown(&read),
        CellDisplay::Text("Launch plan".to_owned()),
        "back on restore"
    );
}

/// A picker gets a first page of choices, not the target's whole database, and a read loads
/// only the target rows its rows link to; `find` searches one picker for a page without
/// script.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_read_loads_linked_targets_and_a_first_page_of_choices(pool: PgPool) {
    let (a, b) = (database(&pool, "A").await, database(&pool, "B").await);
    let link = property(&pool, a, "Bs", relation(b, RelationLimit::None)).await;
    let mut targets = Vec::new();
    for n in 1..=30 {
        targets.push(row(&pool, b, &format!("Target {n:02}")).await);
    }
    let a1 = row(&pool, a, "a1").await;
    store::set_links(&pool, a, a1, link.id, &[targets[24]])
        .await
        .unwrap();

    let read = read::read(&pool, a).await.unwrap();
    assert_eq!(
        read.link_options[&b].len(),
        read::FIRST_CHOICES as usize,
        "a first page"
    );
    let loaded_targets = read
        .related_pages
        .values()
        .filter(|p| p.database_id == b)
        .count();
    assert_eq!(loaded_targets, 1, "only the linked target is loaded");
    assert_eq!(
        read.related_pages[&targets[24].to_string()].title,
        "Target 25"
    );

    let found = read::read_finding(&pool, a, Some((link.id, "target 3")))
        .await
        .unwrap();
    let titles: Vec<&str> = found.link_options[&b]
        .iter()
        .map(|(_, t)| t.as_str())
        .collect();
    assert_eq!(titles, ["Target 30"]);
    // Titles starting with the text come first.
    let choices = store::row_choices(&pool, b, "2", 5).await.unwrap();
    assert_eq!(choices[0].1, "Target 02");
}

/// A dragged column edge stores that column's width in that view only, within the widths a
/// column can have; a view that names no columns yet keeps their order.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_column_width_is_stored_for_one_column_of_one_view(pool: PgPool) {
    use oxidt_notes_core::view_properties;
    let db = database(&pool, "Tasks").await;
    let a = property(&pool, db, "A", PropertyKind::Text).await;
    let b = property(&pool, db, "B", PropertyKind::Text).await;
    let view = store::views(&pool, db).await.unwrap()[0].id;
    let order = |view: &oxidt_notes_core::DatabaseView, properties: &[Property]| {
        view_properties(properties, view)
            .iter()
            .map(|property| property.name.clone())
            .collect::<Vec<_>>()
    };
    let properties = store::properties(&pool, db).await.unwrap();
    let width_of = |view: &oxidt_notes_core::DatabaseView, property: Id| {
        view.config
            .columns
            .iter()
            .find(|column| column.property_id == property)
            .map(|column| column.width)
    };

    assert!(
        store::set_column_width(&pool, db, view, b.id, 312)
            .await
            .unwrap()
    );
    let stored = store::views(&pool, db).await.unwrap().remove(0);
    assert_eq!(width_of(&stored, b.id), Some(312));
    assert_eq!(width_of(&stored, a.id), Some(a.column().width));
    assert_eq!(order(&stored, &properties), ["Name", "A", "B"]);

    // Kept within the bounds.
    for (asked, kept) in [(5000, 1000), (1, 32)] {
        store::set_column_width(&pool, db, view, b.id, asked)
            .await
            .unwrap();
        let stored = store::views(&pool, db).await.unwrap().remove(0);
        assert_eq!(width_of(&stored, b.id), Some(kept));
    }

    // Another database's property or view: nothing is written.
    let other = database(&pool, "Other").await;
    let foreign = property(&pool, other, "X", PropertyKind::Text).await;
    assert!(
        !store::set_column_width(&pool, db, view, foreign.id, 400)
            .await
            .unwrap()
    );
    assert!(
        !store::set_column_width(&pool, other, view, foreign.id, 400)
            .await
            .unwrap()
    );
    let stored = store::views(&pool, db).await.unwrap().remove(0);
    assert_eq!(stored.config.columns.len(), 3);
}

/// A read pairs a row's values with its revision: values older than the revision would let
/// the reader overwrite a change it never saw.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_read_never_pairs_old_values_with_a_newer_revision(pool: PgPool) {
    let db = database(&pool, "Tasks").await;
    let hours = property(&pool, db, "Hours", PropertyKind::Number(Default::default())).await;
    let id = store::add_row(&pool, db, "Brief").await.unwrap();
    // The n-th write stores n at revision n.
    let writer = async {
        for n in 1..=400 {
            store::set_value(&pool, db, id, hours.id, Some(&json!(n)), None)
                .await
                .unwrap();
        }
    };
    let reader = async {
        loop {
            for rows in [
                store::rows(&pool, db).await.unwrap(),
                store::rows_by_ids(&pool, db, &[id]).await.unwrap(),
            ] {
                let value = rows[0]
                    .values
                    .get(&hours.id.to_string())
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default();
                assert!(
                    rows[0].version <= value,
                    "revision {} with the value of revision {value}",
                    rows[0].version
                );
            }
        }
    };
    tokio::select! { () = writer => {}, () = reader => {} }
}

/// A version holds what its own actor wrote, also when the next write waits right behind it
/// (one connection, so the second write takes it as soon as the first lets go).
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_version_is_credited_to_who_wrote_it(pool: PgPool) {
    let page = store::create_page(&pool, None).await.unwrap();
    let db = database(&pool, "Tasks").await;
    let row = store::add_row(&pool, db, "Brief").await.unwrap();
    let one = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let write = async |who: &'static str, at: i64| {
        crate::actor::scope(who, async {
            store::update_page(&one, page, at, None, Some(who), None)
                .await
                .unwrap()
        })
        .await
    };
    let written = tokio::join!(write("Ada", 0), write("Bob", 1));
    assert_eq!(written, (store::Written::Saved, store::Written::Saved));
    let write = async |who: &'static str, at: i64| {
        crate::actor::scope(who, async {
            store::update_row_text(&one, row, at, None, Some(who))
                .await
                .unwrap()
        })
        .await
    };
    let written = tokio::join!(write("Ada", 0), write("Bob", 1));
    assert_eq!(written, (store::Written::Saved, store::Written::Saved));
    for node in [page, row] {
        let versions = store::versions(&pool, node).await.unwrap();
        assert_eq!(versions.len(), 2);
        for meta in versions {
            let version = store::version(&pool, node, meta.id).await.unwrap().unwrap();
            assert_eq!(version.body, version.meta.actor);
        }
    }
}

/// A move names the revision it was decided at, and goes with the rest of the write or not
/// at all.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_stale_or_impossible_move_writes_nothing(pool: PgPool) {
    let home = store::create_page(&pool, None).await.unwrap();
    let page = store::create_page(&pool, None).await.unwrap();
    let db = database(&pool, "Tasks").await;
    let at = store::database(&pool, db).await.unwrap().unwrap().revision;
    let moved = store::update_database(&pool, db, at - 1, None, Some(Some(home))).await;
    assert_eq!(moved.unwrap(), store::Written::Stale);
    let moved = store::update_page(&pool, page, 7, None, None, Some(Some(home))).await;
    assert_eq!(moved.unwrap(), store::Written::Stale);
    // Into itself: the new title is not written either.
    let moved = store::update_page(&pool, page, 0, Some("New"), None, Some(Some(page))).await;
    assert!(matches!(moved.unwrap(), store::Written::Refused(_)));
    let now = store::page(&pool, page).await.unwrap().unwrap();
    assert_eq!(
        (now.title.as_str(), now.parent, now.revision),
        ("", None, 0)
    );

    let moved = store::update_database(&pool, db, at, Some("Work"), Some(Some(home))).await;
    assert_eq!(moved.unwrap(), store::Written::Saved);
    let now = store::database(&pool, db).await.unwrap().unwrap();
    assert_eq!(
        (now.name.as_str(), now.parent, now.revision),
        ("Work", Some(home), at + 1)
    );

    // Two moves that are fine alone and a circle together: one of them goes.
    let both = tokio::join!(
        store::update_page(&pool, page, 0, None, None, Some(Some(home))),
        store::update_page(&pool, home, 0, None, None, Some(Some(page))),
    );
    let saved = [both.0.unwrap(), both.1.unwrap()];
    assert_eq!(
        saved
            .iter()
            .filter(|w| **w == store::Written::Saved)
            .count(),
        1
    );
}

/// A create sent again with its key returns what the first one made.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_create_sent_again_with_its_key_makes_nothing_new(pool: PgPool) {
    let db = database(&pool, "Tasks").await;
    let hours = property(&pool, db, "Hours", PropertyKind::Number(Default::default())).await;
    let properties = store::properties(&pool, db).await.unwrap();
    let add = async |hours_text: &str, request: &str| {
        let fields = [
            ("title".to_owned(), "Brief".to_owned()),
            (format!("p_{}", hours.id), hours_text.to_owned()),
        ];
        let key = Some(Key {
            key: "brief",
            request,
        });
        links::create_row(&pool, db, &properties, &fields, &NumberStyle::ENGLISH, key)
            .await
            .unwrap()
    };
    // Refused: nothing is left behind, not even the key.
    assert!(matches!(add("many", "a").await, Created::Refused(_)));
    assert!(store::rows(&pool, db).await.unwrap().is_empty());
    // Two at once, as a client does that gave up waiting for the first.
    let both = tokio::join!(add("3", "a"), add("3", "a"));
    let ids: Vec<Id> = [&both.0, &both.1]
        .map(|made| match made {
            Created::New(id) | Created::Before(id) => *id,
            Created::Refused(why) => panic!("{why}"),
        })
        .to_vec();
    assert_eq!(ids[0], ids[1]);
    assert_ne!(both.0, both.1, "one made it, the other found it");
    assert_eq!(store::rows(&pool, db).await.unwrap().len(), 1);
    // The same key for something else is a mistake, not that row.
    assert!(matches!(add("4", "b").await, Created::Refused(_)));
    // Someone else's keys are their own.
    let other = crate::actor::scope("Ben", add("3", "a")).await;
    assert!(matches!(other, Created::New(_)));

    let key = Some(Key {
        key: "page",
        request: "a",
    });
    let page = store::create_page_once(&pool, None, "Plan", "Text", key)
        .await
        .unwrap();
    let Created::New(id) = page else {
        panic!("{page:?}")
    };
    let again = store::create_page_once(&pool, None, "Plan", "Text", key)
        .await
        .unwrap();
    assert_eq!(again, Created::Before(id));
    assert_eq!(store::page(&pool, id).await.unwrap().unwrap().body, "Text");
}

/// The list of changes says what happened after a cursor and who did it.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn changes_since_a_cursor_say_what_others_did(pool: PgPool) {
    let seen = async |cursor: Option<i64>| {
        let found = changes::since(&pool, cursor, 100).await.unwrap();
        let lines: Vec<String> = found
            .items
            .iter()
            .map(|c| format!("{} {} {} \"{}\"", c.actor, c.action, c.kind, c.title))
            .collect();
        (lines, found.cursor)
    };
    let db = crate::actor::scope("Ana", database(&pool, "Tasks")).await;
    let (_, cursor) = seen(None).await;
    assert_eq!(seen(Some(cursor)).await, (vec![], cursor));

    // Saves while typing are one line; another writer's is their own.
    let id = crate::actor::scope("Ana", row(&pool, db, "Brief")).await;
    crate::actor::scope("Ben", store::set_row_title(&pool, db, id, "Brief 2", None))
        .await
        .unwrap();
    crate::actor::scope("Ben", store::set_row_title(&pool, db, id, "Brief 3", None))
        .await
        .unwrap();
    let (lines, cursor) = seen(Some(cursor)).await;
    assert_eq!(
        lines,
        ["Ana created row \"Brief\"", "Ben changed row \"Brief 3\""]
    );

    crate::actor::scope("Ana", store::trash(&pool, id))
        .await
        .unwrap();
    store::restore_trash(&pool, id).await.unwrap();
    let (lines, cursor) = seen(Some(cursor)).await;
    assert_eq!(
        lines,
        [
            "Ana trashed row \"Brief 3\"",
            "You restored row \"Brief 3\""
        ]
    );

    // Deleted for good: no line keeps a title, and its rows are not listed one by one.
    store::trash(&pool, db).await.unwrap();
    store::purge_trash(&pool, db).await.unwrap();
    let (lines, _) = seen(Some(cursor)).await;
    assert_eq!(lines, ["You deleted database \"\""]);
    let (lines, _) = seen(Some(0)).await;
    assert_eq!(lines, ["You deleted database \"\""]);
}

/// Changes come in the order they were committed, so a reader with a cursor misses none
/// while others write.
#[sqlx::test(migrator = "oxidt_notes_postgres::MIGRATOR")]
async fn a_reader_misses_no_change_while_others_write(pool: PgPool) {
    let db = database(&pool, "Tasks").await;
    let start = changes::since(&pool, None, 1).await.unwrap().cursor;
    let write = async || {
        for _ in 0..60 {
            store::add_row(&pool, db, "Row").await.unwrap();
        }
    };
    let writers = async { tokio::join!(write(), write(), write(), write()) };
    let mut seen = std::collections::HashSet::new();
    let mut cursor = start;
    let mut read = async || {
        let found = changes::since(&pool, Some(cursor), 7).await.unwrap();
        cursor = found.cursor;
        seen.extend(found.items.iter().map(|c| c.node));
        found.more
    };
    tokio::pin!(writers);
    loop {
        tokio::select! {
            _ = &mut writers => break,
            _ = read() => {}
        }
    }
    while read().await {}
    assert_eq!(seen.len(), 240);
}

/// Two spaces in one database see nothing of each other, nor of the app's tables.
#[sqlx::test(migrations = false)]
async fn a_space_is_its_own(pool: PgPool) {
    sqlx::query("CREATE TABLE pages (mine text)")
        .execute(&pool)
        .await
        .unwrap();
    let name: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut url = url::Url::parse(&std::env::var("DATABASE_URL").unwrap()).unwrap();
    url.set_path(&name);
    let a = oxidt_notes_postgres::open(url.as_str(), "notes_a", 2)
        .await
        .unwrap();
    let b = oxidt_notes_postgres::open(url.as_str(), "notes_b", 2)
        .await
        .unwrap();
    let page = store::create_page(&a, None).await.unwrap();
    assert!(store::page(&a, page).await.unwrap().is_some());
    assert!(store::page(&b, page).await.unwrap().is_none());
    assert_eq!(changes::since(&b, None, 10).await.unwrap().items, []);
    // Opened again: the same space, up to date already.
    let again = oxidt_notes_postgres::open(url.as_str(), "notes_a", 1)
        .await
        .unwrap();
    assert!(store::page(&again, page).await.unwrap().is_some());
    for bad in ["", "Notes", "1a", "a b", "a;drop"] {
        assert!(
            oxidt_notes_postgres::open(url.as_str(), bad, 1)
                .await
                .is_err()
        );
    }
}
