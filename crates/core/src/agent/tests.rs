use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value, json};

use super::*;
use crate::{
    DatabaseRow, DatabaseView, Id, NumberFormats, Property, PropertyKind, PropertyType,
    RelatedPage, TimestampMillis, UnreadableProperty, ViewConfig, ViewType, parse_value,
    query_rows, refusal, value_from_form,
};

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

fn row(title: &str, values: Vec<(Id, Value)>) -> DatabaseRow {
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
            .into_iter()
            .map(|(id, value)| (id.to_string(), value))
            .collect(),
        hidden_links: BTreeMap::new(),
        preview: None,
    }
}

struct Fixture {
    properties: Vec<Property>,
    clients: Id,
    acme: Id,
}

fn fixture() -> Fixture {
    let clients = Id::now_v7();
    Fixture {
        properties: vec![
            property("Name", "title", json!({})),
            property(
                "Hours",
                "number",
                json!({ "format": "number", "unit": "h" }),
            ),
            property("Score", "number", json!({ "format": "percent" })),
            property(
                "Priority",
                "select",
                json!({ "options": [
                    { "id": "o_low", "name": "Low", "color": "blue" },
                    { "id": "o_high", "name": "High", "color": "red" },
                ] }),
            ),
            property(
                "Tags",
                "multi_select",
                json!({ "options": [
                    { "id": "t_a", "name": "a", "color": "blue" },
                    { "id": "t_b", "name": "b", "color": "red" },
                ] }),
            ),
            property("Due", "date", json!({})),
            property("Done", "checkbox", json!({})),
            property("Client", "relation", json!({ "database_id": clients })),
            property("Twice", "formula", json!({ "expression": "1 + 1" })),
        ],
        clients,
        acme: Id::now_v7(),
    }
}

fn by_name<'a>(properties: &'a [Property], name: &str) -> &'a Property {
    properties.iter().find(|p| p.name == name).unwrap()
}

/// What the app's row form save stores for these fields, or its refusal.
fn saved(
    properties: &[Property],
    fields: &[(String, String)],
) -> Result<Map<String, Value>, String> {
    let mut stored = Map::new();
    for property in properties
        .iter()
        .filter(|p| writable(&p.kind) && p.kind != PropertyKind::Title)
    {
        let key = format!("p_{}", property.id);
        let strings: Vec<&str> = fields
            .iter()
            .filter(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
            .collect();
        let raw = value_from_form(&property.kind, &strings);
        match parse_value(&property.kind, &raw) {
            Ok(Some(value)) => {
                stored.insert(property.name.clone(), value.to_json());
            }
            Ok(None) => {}
            Err(()) => {
                return Err(format!(
                    "{}: {}",
                    property.name,
                    refusal(&property.kind, &raw)
                ));
            }
        }
    }
    Ok(stored)
}

#[test]
fn values_written_by_name_read_back_in_the_same_form() {
    let f = fixture();
    let p = |name| by_name(&f.properties, name);
    let rows_of = |db: Id| {
        if db == f.clients {
            vec![
                (f.acme, "Acme".to_owned()),
                (Id::now_v7(), "Beta".to_owned()),
            ]
        } else {
            Vec::new()
        }
    };
    let written: Map<String, Value> = serde_json::from_value(json!({
        "Name": "Brief",
        "Hours": "16 h",
        "Score": "20%",
        "Priority": "high",
        "Tags": ["a", "b"],
        "Due": "2026-11-20/2026-11-24",
        "Done": true,
        "Client": ["Acme"],
    }))
    .unwrap();
    let fields = form_fields(&f.properties, None, &written, rows_of, |_, _| None).unwrap();
    assert!(fields.contains(&("title".to_owned(), "Brief".to_owned())));
    let stored = saved(&f.properties, &fields).unwrap();
    assert_eq!(stored["Hours"], json!(16.0));
    assert_eq!(stored["Score"], json!(0.2));
    assert_eq!(stored["Priority"], json!("o_high"));
    assert_eq!(stored["Tags"], json!(["t_a", "t_b"]));
    assert_eq!(stored["Done"], json!(true));
    // As the app stores and reads it back: relations come as the linked ids.
    let mut values: Vec<(Id, Value)> = stored
        .iter()
        .map(|(name, value)| (p(name).id, value.clone()))
        .collect();
    values.push((p("Client").id, json!([f.acme.to_string()])));
    let row = row("Brief", values);
    let related = BTreeMap::from([(
        f.acme.to_string(),
        RelatedPage {
            title: "Acme".to_owned(),
            icon: None,
            database_id: f.clients,
            key: None,
            href: None,
        },
    )]);
    let read = read_row(&f.properties, &[], &row, &related, &HashMap::new(), None);
    assert_eq!(read["Name"], json!("Brief"));
    assert_eq!(read["Hours"], json!("16 h"));
    assert_eq!(read["Score"], json!("20%"));
    assert_eq!(read["Priority"], json!("High"));
    assert_eq!(read["Tags"], json!(["a", "b"]));
    assert_eq!(read["Due"], json!("2026-11-20/2026-11-24"));
    assert_eq!(read["Done"], json!(true));
    assert_eq!(
        read["Client"],
        json!([{ "id": f.acme.to_string(), "title": "Acme" }])
    );
    // What was read writes back unchanged, computed values left out.
    let mut back = read.clone();
    back.remove("Twice");
    let again = form_fields(&f.properties, Some(&row), &back, rows_of, |_, _| None).unwrap();
    assert_eq!(saved(&f.properties, &again).unwrap(), stored);
    // A partial update keeps everything it does not name.
    let only: Map<String, Value> = serde_json::from_value(json!({ "Hours": 3 })).unwrap();
    let partial = form_fields(&f.properties, Some(&row), &only, rows_of, |_, _| None).unwrap();
    let after = saved(&f.properties, &partial).unwrap();
    assert_eq!(after["Hours"], json!(3.0));
    assert_eq!(after["Priority"], json!("o_high"));
    assert!(partial.contains(&(format!("p_{}", p("Client").id), f.acme.to_string())));
}

#[test]
fn refusals_name_the_property_and_say_what_to_use() {
    let f = fixture();
    let rows_of = |_: Id| {
        vec![
            (Id::now_v7(), "Twin".to_owned()),
            (Id::now_v7(), "Twin".to_owned()),
        ]
    };
    let write = |value: Value| {
        let values: Map<String, Value> = serde_json::from_value(value).unwrap();
        form_fields(&f.properties, None, &values, rows_of, |_, _| None)
    };
    let unknown = write(json!({ "Nope": 1 })).unwrap_err();
    assert!(
        unknown.starts_with("No property named \"Nope\". Properties: \"Name\", \"Hours\""),
        "{unknown}"
    );
    assert!(
        write(json!({ "Twice": 3 }))
            .unwrap_err()
            .starts_with("Twice: it is computed")
    );
    let ambiguous = write(json!({ "Client": ["Twin"] })).unwrap_err();
    assert!(
        ambiguous.starts_with("Client: 2 rows are titled \"Twin\"; use one of their ids"),
        "{ambiguous}"
    );
    assert!(
        write(json!({ "Client": ["Gone"] }))
            .unwrap_err()
            .contains("no row titled \"Gone\"")
    );
    assert_eq!(
        write(json!({ "Done": "yes" })).unwrap_err(),
        "Done: write true or false."
    );
    // A value that does not fit goes through and is refused by the save, with the usual text.
    let fields = write(json!({ "Hours": "lots", "Priority": "Urgent" })).unwrap();
    let refused = saved(&f.properties, &fields).unwrap_err();
    assert_eq!(refused, "Hours: Enter a number, like 12 or 0.5.");
    let fields = write(json!({ "Priority": "Urgent" })).unwrap();
    assert_eq!(
        saved(&f.properties, &fields).unwrap_err(),
        "Priority: Pick one of the options."
    );
    // Two properties with one name.
    let mut twins = f.properties.clone();
    twins.push(property("Hours", "text", json!({})));
    let values: Map<String, Value> = serde_json::from_value(json!({ "Hours": 1 })).unwrap();
    let error = form_fields(&twins, None, &values, rows_of, |_, _| None).unwrap_err();
    assert!(
        error.starts_with("2 properties are named \"Hours\"; use one of their ids"),
        "{error}"
    );
}

#[test]
fn invalid_and_unreadable_values_read_as_such() {
    let f = fixture();
    let hours = by_name(&f.properties, "Hours");
    let lost = UnreadableProperty {
        id: Id::now_v7(),
        name: "Size".to_owned(),
        reason: "Its type \"bogus\" is not one this app knows.".to_owned(),
    };
    let row = row("r", vec![(hours.id, json!("abc")), (lost.id, json!("big"))]);
    let read = read_row(
        &f.properties,
        &[lost],
        &row,
        &BTreeMap::new(),
        &HashMap::new(),
        None,
    );
    assert_eq!(read["Hours"], json!({ "invalid": "abc" }));
    assert_eq!(read["Size"], json!({ "unreadable": "big" }));
}

#[test]
fn describe_says_how_to_write_every_property() {
    let f = fixture();
    let view = crate::DatabaseView {
        id: Id::now_v7(),
        name: "Urgent".to_owned(),
        view_type: ViewType::Table,
        config: {
            let mut config = ViewConfig::for_view(ViewType::Table, &f.properties);
            config.filter = filter(
                &f.properties,
                &[AgentRule {
                    property: "Hours".to_owned(),
                    operator: ">".to_owned(),
                    value: json!("3 h"),
                }],
                &HashMap::new(),
            )
            .unwrap();
            config.columns[0].width = 320;
            config.sorts = sorts(
                &f.properties,
                &[AgentSort {
                    property: "Priority".to_owned(),
                    direction: Some("desc".to_owned()),
                }],
            )
            .unwrap();
            config
        },
        position: 0,
    };
    let lost = UnreadableProperty {
        id: Id::now_v7(),
        name: "Size".to_owned(),
        reason: "Its type \"bogus\" is not one this app knows.".to_owned(),
    };
    let described = describe(
        "Tasks",
        &f.properties,
        &[lost],
        &[view],
        |_| Some("Clients".to_owned()),
        &HashMap::new(),
    );
    let property = |name: &str| {
        described["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(property("Hours")["example"], json!("16 h"));
    assert_eq!(property("Score")["example"], json!("20%"));
    assert_eq!(
        property("Priority")["write"],
        json!("One option name: \"Low\", \"High\".")
    );
    assert_eq!(property("Priority")["options"], json!(["Low", "High"]));
    assert!(
        property("Client")["write"]
            .as_str()
            .unwrap()
            .starts_with("Rows of Clients")
    );
    assert_eq!(property("Twice")["read_only"], json!(true));
    assert_eq!(property("Twice")["formula"], json!("1 + 1"));
    assert_eq!(
        described["views"][0]["filter"],
        json!(["Hours is more than 3\u{2009}h"])
    );
    assert_eq!(
        described["views"][0]["sort"],
        json!(["Priority, descending"])
    );
    assert_eq!(described["views"][0]["widths"], json!({ "Name": 320 }));
    // A board's hidden columns, by name.
    let mut board = ViewConfig::for_view(ViewType::Board, &f.properties);
    board.group_by = Some(by_name(&f.properties, "Priority").id);
    board.hidden_groups = vec![None, Some("o_low".to_owned())];
    let board = crate::DatabaseView {
        id: Id::now_v7(),
        name: "Board".to_owned(),
        view_type: ViewType::Board,
        config: board,
        position: 1,
    };
    let on_board = describe(
        "Tasks",
        &f.properties,
        &[],
        &[board],
        |_| None,
        &HashMap::new(),
    );
    assert_eq!(
        on_board["views"][0]["hidden_columns"],
        json!(["No Priority", "Low"])
    );
    assert_eq!(described["unreadable_properties"][0]["name"], json!("Size"));
    // Every example writes.
    for entry in described["properties"].as_array().unwrap() {
        if entry["read_only"] == json!(true) || entry["type"] == "relation" {
            continue;
        }
        let values: Map<String, Value> =
            serde_json::from_value(json!({ entry["name"].as_str().unwrap(): entry["example"] }))
                .unwrap();
        let fields =
            form_fields(&f.properties, None, &values, |_| Vec::new(), |_, _| None).unwrap();
        saved(&f.properties, &fields).unwrap();
    }
}

#[test]
fn describe_names_the_chart_metric_and_grouping() {
    let f = fixture();
    let mut config = ViewConfig::for_view(ViewType::Chart, &f.properties);
    config.chart.as_mut().unwrap().group_by = Some(by_name(&f.properties, "Priority").id);
    let view = DatabaseView {
        id: Id::now_v7(),
        name: "Workload".into(),
        view_type: ViewType::Chart,
        config,
        position: 0,
    };
    let data = describe(
        "Tasks",
        &f.properties,
        &[],
        &[view],
        |_| None,
        &HashMap::new(),
    );
    assert_eq!(
        data["views"][0]["chart"],
        json!({
            "kind": "bar", "metric": "Hours", "group_by": "Priority", "aggregate": "sum"
        })
    );
}

#[test]
fn repeated_names_use_ids_even_when_only_one_column_is_shown() {
    let a = property("Cost", "text", json!({}));
    let b = property("Cost", "text", json!({}));
    let broken = UnreadableProperty {
        id: Id::now_v7(),
        name: "Cost".into(),
        reason: "Unknown type".into(),
    };
    let row = row(
        "r",
        vec![
            (a.id, json!("A")),
            (b.id, json!("B")),
            (broken.id, json!("C")),
        ],
    );
    let properties = [a, b];
    let read = |columns: Option<&[Id]>| {
        read_row(
            &properties,
            std::slice::from_ref(&broken),
            &row,
            &BTreeMap::new(),
            &HashMap::new(),
            columns,
        )
    };
    let values = read(None);
    let mut view = DatabaseView {
        id: Id::now_v7(),
        name: "Costs".into(),
        view_type: ViewType::Table,
        config: ViewConfig::for_properties(&properties),
        position: 0,
    };
    view.config.columns[0].width = 320;
    view.config.columns[1].width = 400;
    let schema = describe("", &properties, &[], &[view], |_| None, &HashMap::new());
    assert_eq!(values.len(), 3);
    for (index, (p, value)) in properties.iter().zip(["A", "B"]).enumerate() {
        let key = p.id.to_string();
        assert_eq!(schema["properties"][index]["id"], json!(p.id));
        assert_eq!(schema["views"][0]["widths"][&key], [320, 400][index]);
        assert_eq!(values[&key], json!(value));
        assert_eq!(read(Some(&[p.id]))[&key], json!(value));
        assert_eq!(find_property(&properties, &key).unwrap().id, p.id);
    }
    assert_eq!(values[&broken.id.to_string()], json!({"unreadable": "C"}));
}

#[test]
fn invalid_conditions_are_refused_before_querying() {
    let f = fixture();
    let condition = |property: &str, operator: &str, value: Value| {
        let rule = AgentRule {
            property: property.into(),
            operator: operator.into(),
            value,
        };
        filter(&f.properties, &[rule], &HashMap::new())
    };
    assert!(condition("Due", "before", json!("typo")).is_err());
    assert!(condition("Due", "before", json!("2026-02-29")).is_err());
    assert!(condition("Due", "before", json!("tomorrow")).is_ok());
    assert!(condition("Due", "before", json!("2026-02-28T15:00:00+01:00")).is_ok());
    assert!(condition("Done", "is", json!("typo")).is_err());
    assert!(condition("Done", "is", json!(false)).is_ok());
}

#[test]
fn row_pages_resume_after_the_last_sort_key_even_when_the_row_is_gone() {
    use crate::{PageRequest, QueryContext, SortDirection, ViewSort, query_page};

    let f = fixture();
    let hours = by_name(&f.properties, "Hours").id;
    let task = |name, n| row(name, vec![(hours, json!(n))]);
    let rows = vec![task("a", 9), task("b", 7), task("c", 2), row("d", vec![])];
    let ctx = QueryContext {
        user_id: Id::nil(),
        now: jiff::Timestamp::UNIX_EPOCH,
        time_zone: jiff::tz::TimeZone::UTC,
        members: HashMap::new(),
        related: HashMap::new(),
    };
    let sort = ViewSort {
        property_id: hours,
        direction: SortDirection::Desc,
    };
    let request = PageRequest {
        database_id: Id::now_v7(),
        row_ids: None,
        limit: 2,
        cursor: None,
        search: None,
    };
    let filter = Default::default();
    let page =
        |rows, sort, request| query_page(rows, &f.properties, &filter, &[sort], &ctx, request);
    let first = page(rows.clone(), sort.clone(), request).unwrap();
    assert_eq!(first.count, 4);
    assert_eq!(first.rows[1].title, "b");
    let cursor = first.next_cursor.as_deref().unwrap();
    let after = PageRequest {
        cursor: Some(cursor),
        ..request
    };
    let mut inserted = rows.clone();
    inserted.push(task("x", 10));
    for changed in [inserted, rows[1..].to_vec(), rows[2..].to_vec()] {
        let count = changed.len();
        let next = page(changed, sort.clone(), after).unwrap();
        assert_eq!(next.count, count);
        assert_eq!(
            next.rows
                .iter()
                .map(|r| r.title.as_str())
                .collect::<Vec<_>>(),
            ["c", "d"]
        );
        assert!(next.next_cursor.is_none());
    }
    let asc = ViewSort {
        direction: SortDirection::Asc,
        ..sort
    };
    assert!(page(rows.clone(), asc, after).is_err());
    let other_db = PageRequest {
        database_id: Id::now_v7(),
        ..after
    };
    let malformed = PageRequest {
        cursor: Some("2"),
        ..request
    };
    assert!(page(rows.clone(), sort.clone(), other_db).is_err());
    assert!(page(rows.clone(), sort.clone(), malformed).is_err());
    let mut changed = f.properties;
    changed.iter_mut().find(|p| p.id == hours).unwrap().kind = PropertyKind::Text;
    assert!(query_page(rows, &changed, &filter, &[sort], &ctx, after).is_err());
}

#[test]
fn queries_filter_sort_and_page_by_name() {
    let f = fixture();
    let p = |name| by_name(&f.properties, name);
    let rows = vec![
        row(
            "a",
            vec![
                (p("Hours").id, json!(5)),
                (p("Priority").id, json!("o_low")),
            ],
        ),
        row(
            "b",
            vec![
                (p("Hours").id, json!(1)),
                (p("Priority").id, json!("o_high")),
            ],
        ),
        row(
            "c",
            vec![
                (p("Hours").id, json!(9)),
                (p("Priority").id, json!("o_high")),
            ],
        ),
    ];
    let rules = [AgentRule {
        property: "priority".to_owned(),
        operator: "is".to_owned(),
        value: json!("High"),
    }];
    let group = filter(&f.properties, &rules, &HashMap::new()).unwrap();
    let order = sorts(
        &f.properties,
        &[AgentSort {
            property: "Hours".to_owned(),
            direction: Some("desc".to_owned()),
        }],
    )
    .unwrap();
    let ctx = crate::QueryContext {
        user_id: Id::nil(),
        now: jiff::Timestamp::UNIX_EPOCH,
        time_zone: jiff::tz::TimeZone::UTC,
        members: HashMap::new(),
        related: HashMap::new(),
    };
    let found = query_rows(rows, &f.properties, &group, &order, &ctx);
    let titles: Vec<&str> = found.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["c", "b"]);
    let (first, next) = page(found, 1, None);
    assert_eq!(first[0].title, "c");
    assert_eq!(next.as_deref(), Some("1"));
    let bad = filter(
        &f.properties,
        &[AgentRule {
            property: "Done".to_owned(),
            operator: "contains".to_owned(),
            value: json!("x"),
        }],
        &HashMap::new(),
    )
    .unwrap_err();
    assert!(
        bad.starts_with("Done: \"contains\" does not apply to it; use one of:"),
        "{bad}"
    );
    assert_eq!(
        columns(&f.properties, &["Hours".to_owned(), "Due".to_owned()]).unwrap(),
        [p("Hours").id, p("Due").id]
    );
}

/// An agent reads created and edited times as RFC 3339 and a computed date as stored, whatever
/// format people see them in.
#[test]
fn an_agent_reads_times_and_computed_dates_machine_readable() {
    use crate::{DateConfig, Property, PropertyKind, TimestampMillis};
    let created = Property {
        id: Id::now_v7(),
        name: "Created".to_owned(),
        kind: PropertyKind::CreatedTime(DateConfig::default()),
        position: 0,
    };
    let formula = Property {
        id: Id::now_v7(),
        name: "Next".to_owned(),
        kind: PropertyKind::Formula(Default::default()),
        position: 0,
    };
    let mut row = crate::DatabaseRow {
        id: Id::now_v7(),
        title: String::new(),
        icon: None,
        position: 0,
        version: 0,
        created_at: TimestampMillis::from_millis(1_793_086_380_000),
        created_by: Id::nil(),
        updated_at: TimestampMillis::from_millis(0),
        updated_by: Id::nil(),
        has_content: false,
        values: BTreeMap::new(),
        hidden_links: BTreeMap::new(),
        preview: None,
    };
    row.values.insert(
        formula.id.to_string(),
        json!({ "start": "2026-11-20", "end": "2026-11-24" }),
    );
    let read = |property: &Property| read_value(property, &row, &BTreeMap::new(), &HashMap::new());
    assert_eq!(
        read(&created),
        json!(TimestampMillis::from_millis(1_793_086_380_000).to_string())
    );
    assert!(
        read(&created)
            .as_str()
            .unwrap()
            .starts_with("2026-10-27T07:33")
    );
    assert_eq!(read(&formula), json!("2026-11-20/2026-11-24"));
}

fn spec(value: Value) -> PropertySpec {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_property_spec_becomes_the_add_property_forms_fields() {
    let f = fixture();
    let none = |_: Id| Vec::new();
    let hours = spec(
        json!({ "name": "Effort", "type": "number", "format": "number", "unit": "h", "decimals": 1 }),
    );
    let fields = add_fields(&hours, &f.properties, &none).unwrap();
    assert_eq!(
        fields,
        [
            ("name".to_owned(), "Effort".to_owned()),
            ("type".to_owned(), "number".to_owned()),
            ("format".to_owned(), "number".to_owned()),
        ]
    );
    // The form takes the format; the unit and decimals follow as an edit of the new property.
    let added = property("Effort", "number", json!({ "format": "number" }));
    let rest = settings_after_add(&hours, &added).unwrap();
    let edits = settings_edits(&added, &rest, &f.properties, &none).unwrap();
    let edit: HashMap<_, _> = edits[0].iter().cloned().collect();
    assert_eq!(edit["action"], "number");
    assert_eq!(edit["unit"], "h");
    assert_eq!(edit["decimals"], "1");
    let plain = spec(json!({ "name": "Count", "type": "number" }));
    assert!(settings_after_add(&plain, &added).is_none());
    // Options are one per line; a name with a line break is refused.
    let options = spec(json!({ "name": "Size", "type": "select", "options": ["S", "M, L"] }));
    assert!(
        add_fields(&options, &f.properties, &none)
            .unwrap()
            .contains(&("options".to_owned(), "S\nM, L".to_owned()))
    );
    let bad = spec(json!({ "name": "Size", "type": "select", "options": ["S\nM"] }));
    assert_eq!(
        add_fields(&bad, &f.properties, &none).unwrap_err(),
        "Size: an option name is one line (\"S\nM\")."
    );
    // A relation limited to one, two-way.
    let link = spec(
        json!({ "name": "Owner", "type": "relation", "links_to": f.clients.to_string(), "limit": "one", "two_way": true }),
    );
    let fields = add_fields(&link, &f.properties, &none).unwrap();
    for wanted in [
        ("database", f.clients.to_string()),
        ("limit", "one".to_owned()),
        ("two_way", "on".to_owned()),
    ] {
        assert!(
            fields.contains(&(wanted.0.to_owned(), wanted.1.clone())),
            "{wanted:?}"
        );
    }
    // Unknown keys are refused, so a typo is not silently ignored.
    assert!(
        serde_json::from_value::<PropertySpec>(
            json!({ "name": "X", "type": "text", "colour": "red" })
        )
        .is_err()
    );
}

#[test]
fn a_rollup_names_its_relation_and_property() {
    let f = fixture();
    let client_hours = property(
        "Hours",
        "number",
        json!({ "format": "number", "unit": "h" }),
    );
    let target = client_hours.clone();
    let clients = f.clients;
    let targets = move |db: Id| {
        if db == clients {
            vec![target.clone()]
        } else {
            Vec::new()
        }
    };
    let sum = spec(
        json!({ "name": "Client hours", "type": "rollup", "rollup_relation": "client", "rollup_property": "hours", "rollup_function": "sum" }),
    );
    let fields = add_fields(&sum, &f.properties, &targets).unwrap();
    let client = by_name(&f.properties, "Client");
    assert!(fields.contains(&("rollup_relation".to_owned(), client.id.to_string())));
    assert!(fields.contains(&("rollup_property".to_owned(), client_hours.id.to_string())));
    assert!(fields.contains(&("rollup_function".to_owned(), "sum".to_owned())));
    let wrong = spec(
        json!({ "name": "R", "type": "rollup", "rollup_relation": "Hours", "rollup_property": "Hours" }),
    );
    assert_eq!(
        add_fields(&wrong, &f.properties, &targets).unwrap_err(),
        "R: Hours is not a relation."
    );
    let missing = spec(
        json!({ "name": "R", "type": "rollup", "rollup_relation": "Client", "rollup_property": "Cost" }),
    );
    assert!(
        add_fields(&missing, &f.properties, &targets)
            .unwrap_err()
            .starts_with("R: in the linked database: No property named \"Cost\"")
    );
}

#[test]
fn settings_that_do_not_fit_and_unknown_types_are_refused() {
    let f = fixture();
    let none = |_: Id| Vec::new();
    let done = by_name(&f.properties, "Done");
    let settings: Settings = serde_json::from_value(json!({ "format": "percent" })).unwrap();
    assert_eq!(
        settings_edits(done, &settings, &f.properties, &none).unwrap_err(),
        "Done: those settings do not fit a checkbox property."
    );
    let hours = by_name(&f.properties, "Hours");
    assert!(
        type_change(hours, "colour")
            .unwrap_err()
            .starts_with("Unknown type \"colour\"; Hours can change to: ")
    );
    assert_eq!(type_change(hours, " text ").unwrap(), PropertyType::Text);
    assert!(
        cannot_change(hours, PropertyType::Relation)
            .starts_with("Hours cannot change to relation; it can change to: ")
    );
}

#[test]
fn an_option_change_becomes_the_option_forms_fields() {
    let f = fixture();
    let priority = by_name(&f.properties, "Priority");
    let change: OptionChange =
        serde_json::from_value(json!({ "op": "move_up", "option": "high" })).unwrap();
    assert_eq!(
        option_fields(priority, &change).unwrap(),
        [
            ("action".to_owned(), "option".to_owned()),
            ("op".to_owned(), "up".to_owned()),
            ("option".to_owned(), "o_high".to_owned()),
        ]
    );
    let rename: OptionChange =
        serde_json::from_value(json!({ "op": "rename", "option": "Low", "name": "Later" }))
            .unwrap();
    assert!(
        option_fields(priority, &rename)
            .unwrap()
            .contains(&("name".to_owned(), "Later".to_owned()))
    );
    let gone: OptionChange =
        serde_json::from_value(json!({ "op": "delete", "option": "Urgent" })).unwrap();
    assert_eq!(
        option_fields(priority, &gone).unwrap_err(),
        "Priority: no option named \"Urgent\"; options: \"Low\", \"High\"."
    );
}

#[test]
fn a_view_edit_changes_the_config_by_name() {
    let f = fixture();
    let p = |name| by_name(&f.properties, name);
    let mut view = DatabaseView {
        id: Id::now_v7(),
        name: "All".to_owned(),
        view_type: ViewType::Board,
        config: ViewConfig::for_view(ViewType::Board, &f.properties),
        position: 0,
    };
    let edit: ViewEdit = serde_json::from_value(json!({
        "filter": [{ "property": "Hours", "operator": ">", "value": "10 h" }],
        "sort": [{ "property": "Due", "direction": "desc" }],
        "shown": ["Score", "Hours"],
        "group_by": "priority",
        "hide_columns": ["No Priority", "Low"],
        "hide_empty_columns": true,
    }))
    .unwrap();
    let changed = edit_view(&mut view, &edit, &f.properties, &NumberFormats::default()).unwrap();
    assert_eq!(
        changed,
        [
            "filter",
            "sort",
            "shown",
            "group_by",
            "hide_columns",
            "hide_empty_columns"
        ]
    );
    assert_eq!(view.config.group_by, Some(p("Priority").id));
    assert_eq!(view.config.hidden_groups, [None, Some("o_low".to_owned())]);
    assert!(view.config.hide_empty_groups);
    assert_eq!(
        view.config.card_properties[..2],
        [p("Score").id, p("Hours").id]
    );
    // Showing a column again.
    let show: ViewEdit = serde_json::from_value(json!({ "show_columns": ["low"] })).unwrap();
    edit_view(&mut view, &show, &f.properties, &NumberFormats::default()).unwrap();
    assert_eq!(view.config.hidden_groups, [None]);
    // A column that is not one of the grouping's, and widths on a table.
    let bad: ViewEdit = serde_json::from_value(json!({ "hide_columns": ["Urgent"] })).unwrap();
    assert_eq!(
        edit_view(&mut view, &bad, &f.properties, &NumberFormats::default()).unwrap_err(),
        "No column \"Urgent\"; columns: \"No Priority\", \"Low\", \"High\"."
    );
    let mut table = DatabaseView {
        view_type: ViewType::Table,
        config: ViewConfig::for_view(ViewType::Table, &f.properties),
        ..view.clone()
    };
    let wide: ViewEdit = serde_json::from_value(json!({ "widths": { "Name": 100000 } })).unwrap();
    edit_view(&mut table, &wide, &f.properties, &NumberFormats::default()).unwrap();
    let name = table
        .config
        .columns
        .iter()
        .find(|c| c.property_id == p("Name").id)
        .unwrap();
    assert!(name.width < 10000);
    let ungrouped: ViewEdit = serde_json::from_value(json!({ "hide_columns": ["Low"] })).unwrap();
    assert_eq!(
        edit_view(
            &mut table,
            &ungrouped,
            &f.properties,
            &NumberFormats::default()
        )
        .unwrap_err(),
        "Board columns need a view grouped by a property (group_by)."
    );
    // Views by name or id; a new view's type and name.
    let views = [view.clone()];
    assert_eq!(find_view(&views, "All").unwrap().id, view.id);
    assert_eq!(
        find_view(&views, "Nope").unwrap_err(),
        "No view named \"Nope\". Views: \"All\"."
    );
    assert_eq!(
        view_type(Some("gallery")).unwrap_err(),
        "A view is a table, board or list, not \"gallery\"."
    );
    assert_eq!(view_type(None).unwrap(), ViewType::Table);
    assert!(view_name("  ").is_err());
}

#[cfg(feature = "schemars")]
#[test]
fn the_input_types_publish_their_schemas() {
    let schema = serde_json::to_value(schemars::schema_for!(PropertySpec)).unwrap();
    assert_eq!(
        schema["properties"]["type"]["description"]
            .as_str()
            .unwrap()
            .split(',')
            .next(),
        Some("text")
    );
    assert!(
        schema["properties"]["unit"]["description"]
            .as_str()
            .unwrap()
            .contains("like h or kg")
    );
    assert_eq!(schema["additionalProperties"], json!(false));
    let rule = serde_json::to_value(schemars::schema_for!(ViewEdit)).unwrap();
    assert!(rule.to_string().contains("is_empty, is_not_empty"));
}
