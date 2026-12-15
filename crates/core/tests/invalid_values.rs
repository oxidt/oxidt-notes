//! A stored value that does not fit its property (text in a number, an option that is gone,
//! written by something other than this crate or under older rules): every reader counts it
//! as empty, the display says it is not valid, and nothing panics.

use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    CellDisplay, ComputeInput, DatabaseError, DatabaseRow, ExportRow, FilterGroup, FilterOperator,
    FilterRule, Id, Property, PropertyKind, QueryContext, RollupTarget, SortDirection, StatusGroup,
    TimestampMillis, ViewConfig, ViewSort, ViewType, board, cell_display, cell_text, compute,
    query_rows,
};
use serde_json::{Value, json};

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

fn row(title: &str, values: &[(Id, Value)]) -> DatabaseRow {
    DatabaseRow {
        id: Id::now_v7(),
        title: title.to_owned(),
        icon: None,
        position: 0,
        version: 0,
        created_at: TimestampMillis::from_millis(0),
        created_by: Id::nil(),
        updated_at: TimestampMillis::from_millis(0),
        updated_by: Id::nil(),
        has_content: false,
        values: values
            .iter()
            .map(|(id, value)| (id.to_string(), value.clone()))
            .collect(),
        hidden_links: BTreeMap::new(),
        preview: None,
    }
}

fn select() -> Property {
    property(
        "Priority",
        "select",
        json!({ "options": [{ "id": "o_high", "name": "High", "color": "red" }] }),
    )
}

fn status() -> Property {
    property(
        "Stage",
        "status",
        json!({ "options": [
            { "id": "s_todo", "name": "Not started", "color": "default", "group": "todo" },
            { "id": "s_done", "name": "Done", "color": "green", "group": "done" },
        ] }),
    )
}

fn shown(property: &Property, row: &DatabaseRow) -> CellDisplay {
    cell_display(
        property,
        row,
        &HashMap::new(),
        &BTreeMap::new(),
        &HashMap::new(),
    )
}

fn context() -> QueryContext {
    QueryContext {
        user_id: Id::nil(),
        now: jiff::Timestamp::UNIX_EPOCH,
        time_zone: jiff::tz::TimeZone::UTC,
        members: HashMap::new(),
        related: HashMap::new(),
    }
}

#[test]
fn an_invalid_value_shows_as_not_valid_with_its_raw_text() {
    let hours = property("Hours", "number", json!({}));
    let priority = select();
    let stage = status();
    let done = property("Done", "checkbox", json!({}));
    let due = property("Due", "date", json!({}));
    let bad = row(
        "Bad",
        &[
            (hours.id, json!("abc")),
            (priority.id, json!("gone")),
            (stage.id, json!("nope")),
            (done.id, json!("yes")),
            (due.id, json!({ "start": "garbage" })),
        ],
    );
    let invalid = |text: &str| CellDisplay::Invalid(text.to_owned());
    assert_eq!(shown(&hours, &bad), invalid("abc"));
    assert_eq!(shown(&priority, &bad), invalid("gone"));
    assert_eq!(shown(&stage, &bad), invalid("nope"));
    assert_eq!(shown(&done, &bad), invalid("yes"));
    assert_eq!(shown(&due, &bad), invalid(r#"{"start":"garbage"}"#));
    // A valid value, an empty one and a stored `false` read as before.
    let good = row("Good", &[(hours.id, json!(2)), (done.id, json!(false))]);
    assert_eq!(shown(&hours, &good), CellDisplay::Number("2".to_owned()));
    assert_eq!(shown(&done, &good), CellDisplay::Checkbox(false));
    assert_eq!(shown(&priority, &good), CellDisplay::Empty);
    // The raw text is capped.
    let long = row("Long", &[(hours.id, json!("x".repeat(1000)))]);
    let CellDisplay::Invalid(text) = shown(&hours, &long) else {
        panic!("not invalid");
    };
    assert_eq!(text.chars().count(), 201);
    assert!(text.ends_with('…'));
}

#[test]
fn filters_and_sorts_count_an_invalid_value_as_empty() {
    let hours = property("Hours", "number", json!({}));
    let properties = vec![property("Name", "title", json!({})), hours.clone()];
    let rows = vec![
        row("Sixteen", &[(hours.id, json!(16))]),
        row("Bad", &[(hours.id, json!("abc"))]),
        row("Two", &[(hours.id, json!(2))]),
        row("None", &[]),
    ];
    let titles = |rows: Vec<DatabaseRow>| rows.into_iter().map(|row| row.title).collect::<Vec<_>>();
    let rule = |operator, value| {
        FilterGroup::all(vec![FilterRule {
            property_id: hours.id,
            operator,
            value,
        }])
    };
    let empty = query_rows(
        rows.clone(),
        &properties,
        &rule(FilterOperator::IsEmpty, Value::Null),
        &[],
        &context(),
    );
    assert_eq!(titles(empty), ["Bad", "None"]);
    let more = query_rows(
        rows.clone(),
        &properties,
        &rule(FilterOperator::Gt, json!(1)),
        &[],
        &context(),
    );
    assert_eq!(titles(more), ["Sixteen", "Two"]);
    let sorted = query_rows(
        rows,
        &properties,
        &FilterGroup::default(),
        &[ViewSort {
            property_id: hours.id,
            direction: SortDirection::Asc,
        }],
        &context(),
    );
    assert_eq!(titles(sorted), ["Two", "Sixteen", "Bad", "None"]);
}

#[test]
fn a_board_groups_an_invalid_value_as_empty() {
    let priority = select();
    let stage = status();
    let properties = vec![
        property("Name", "title", json!({})),
        priority.clone(),
        stage.clone(),
    ];
    let rows = vec![
        row("High", &[(priority.id, json!("o_high"))]),
        row(
            "Gone",
            &[(priority.id, json!("gone")), (stage.id, json!("nope"))],
        ),
        row("Number", &[(priority.id, json!(42))]),
    ];
    let mut config = ViewConfig::for_view(ViewType::Board, &properties);
    config.group_by = Some(priority.id);
    let by_priority = board::columns(&config, &properties, &rows).unwrap();
    let groups: Vec<(Option<String>, Vec<usize>)> = by_priority
        .columns
        .iter()
        .map(|column| (column.group.clone(), column.rows.clone()))
        .collect();
    assert_eq!(
        groups,
        [(None, vec![1, 2]), (Some("o_high".to_owned()), vec![0])]
    );
    assert!(
        by_priority
            .targets
            .iter()
            .all(|(group, _)| group.as_deref() != Some("gone"))
    );
    // An invalid status is in the first "to do" option, as an empty one is.
    config.group_by = Some(stage.id);
    let by_stage = board::columns(&config, &properties, &rows).unwrap();
    let PropertyKind::Status(options) = &stage.kind else {
        panic!("not a status");
    };
    let todo = options
        .iter()
        .find(|option| option.group == StatusGroup::Todo)
        .map(|option| option.id.clone());
    let first = by_stage
        .columns
        .iter()
        .find(|column| column.group == todo)
        .unwrap();
    assert_eq!(first.rows, [0, 1, 2]);
    assert!(
        by_stage
            .targets
            .iter()
            .all(|(group, _)| group.as_deref() != Some("nope"))
    );
}

#[test]
fn rollups_formulas_and_exports_count_an_invalid_value_as_empty() {
    let tasks_db = Id::now_v7();
    let hours = property("Hours", "number", json!({}));
    let task_properties = vec![property("Name", "title", json!({})), hours.clone()];
    let tasks = [
        row("Six", &[(hours.id, json!(6))]),
        row("Bad", &[(hours.id, json!("abc"))]),
    ];
    let relation = property("Tasks", "relation", json!({ "database_id": tasks_db }));
    let total = property(
        "Total",
        "rollup",
        json!({
            "relation_property_id": relation.id,
            "target_property_id": hours.id,
            "function": "sum",
        }),
    );
    let filled = property(
        "Filled",
        "rollup",
        json!({
            "relation_property_id": relation.id,
            "target_property_id": hours.id,
            "function": "count_values",
        }),
    );
    let own = property("Own", "number", json!({}));
    let double = property(
        "Double",
        "formula",
        json!({ "expression": "if(empty(prop(\"Own\")), \"empty\", \"set\")" }),
    );
    let properties = vec![
        property("Name", "title", json!({})),
        relation.clone(),
        total.clone(),
        filled.clone(),
        own.clone(),
        double.clone(),
    ];
    let mut projects = vec![row(
        "P",
        &[
            (relation.id, json!([tasks[0].id, tasks[1].id])),
            (own.id, json!("abc")),
        ],
    )];
    let task_rows: HashMap<String, DatabaseRow> = tasks
        .iter()
        .map(|task| (task.id.to_string(), task.clone()))
        .collect();
    let none = BTreeMap::new();
    let targets = HashMap::from([(
        tasks_db,
        RollupTarget {
            properties: &task_properties,
            rows: &task_rows,
            related_pages: &none,
        },
    )]);
    compute(
        &properties,
        &mut projects,
        &ComputeInput {
            tz: "UTC",
            people: &HashMap::new(),
            related_pages: &none,
            targets: &targets,
        },
    );
    let value = |property: &Property| projects[0].values.get(&property.id.to_string()).cloned();
    assert_eq!(value(&total), Some(json!(6.0)));
    assert_eq!(value(&filled), Some(json!(1)));
    assert_eq!(value(&double), Some(json!("empty")));
    let export = ExportRow::new(&properties, &projects[0], &none, &HashMap::new());
    assert_eq!(cell_text(&own, &export, &HashMap::new()), "");
}

#[test]
fn an_unreadable_view_always_uses_a_default_table() {
    let id = Id::now_v7();
    for (kind, config) in [
        ("board", json!({"unknown": true})),
        ("unknown", json!({"wrap_cells": true})),
    ] {
        let (view, readable) =
            oxidt_notes_core::DatabaseView::read_stored(id, "Work".into(), kind, config, 2);
        assert!(!readable);
        assert_eq!(view.view_type, ViewType::Table);
        assert_eq!(view.config, ViewConfig::default());
        assert_eq!(
            (view.id, view.name.as_str(), view.position),
            (id, "Work", 2)
        );
    }
}

#[test]
fn an_unreadable_property_says_why() {
    let reason = |property_type: &str, config: &str| match Property::from_stored(
        &Id::now_v7().to_string(),
        "X".into(),
        property_type,
        config,
        0,
    ) {
        Err(DatabaseError::Corrupt(reason)) => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        reason("bogus", "{}"),
        r#"Its type "bogus" is not one this app knows."#
    );
    assert_eq!(reason("number", "{"), "Its settings are not valid JSON.");
    assert_eq!(
        reason("select", r#"{"options": 3}"#),
        "Its settings do not fit a select property."
    );
    assert!(reason(&"y".repeat(500), "{}").chars().count() < 120);
}

#[test]
fn one_stored_value_shows_as_its_cell_does() {
    use oxidt_notes_core::value_display;
    let hours = property(
        "Hours",
        "number",
        json!({ "format": "number", "unit": "h" }),
    );
    let priority = select();
    assert_eq!(
        value_display(&hours, Some(&json!(31))),
        CellDisplay::Number("31\u{2009}h".to_owned())
    );
    assert_eq!(value_display(&hours, None), CellDisplay::Empty);
    assert_eq!(
        value_display(&hours, Some(&json!("abc"))),
        CellDisplay::Invalid("abc".to_owned())
    );
    assert!(
        matches!(value_display(&priority, Some(&json!("o_high"))), CellDisplay::Tags(tags) if tags[0].name == "High")
    );
}

#[test]
fn an_unticked_box_and_a_default_status_are_values_to_a_reader() {
    let done = property("Done", "checkbox", json!({}));
    let stage = status();
    let note = property("Note", "text", json!({}));
    let empty = row("r", &[]);
    assert!(shown(&done, &empty).shows_value());
    assert!(shown(&stage, &empty).shows_value());
    assert!(!shown(&note, &empty).shows_value());
    assert!(shown(&note, &row("r", &[(note.id, json!("x"))])).shows_value());
}
