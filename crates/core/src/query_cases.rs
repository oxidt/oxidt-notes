//! Runs the cases in `cases/` against `query_rows`.

use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;

use crate::{Id, TimestampMillis};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;

use super::{QueryContext, query_rows};
use crate::{DatabaseRow, FilterGroup, Property, ViewSort};

struct Fixture {
    properties: Vec<Property>,
    rows: Vec<DatabaseRow>,
    ctx: QueryContext,
    cases: Vec<Value>,
}

fn load(name: &str) -> Fixture {
    let path = format!("{}/cases/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let id = |value: &Value| Id::from_str(value.as_str().unwrap()).unwrap();
    let millis = |value: &Value| {
        TimestampMillis::from_millis(
            Timestamp::from_str(value.as_str().unwrap())
                .unwrap()
                .as_millisecond(),
        )
    };
    let properties = file["properties"]
        .as_array()
        .unwrap()
        .iter()
        .map(|property| {
            Property::from_stored(
                property["id"].as_str().unwrap(),
                text(&property["name"]),
                property["type"].as_str().unwrap(),
                &property["config"].to_string(),
                property["position"].as_i64().unwrap(),
            )
            .unwrap_or_else(|_| panic!("property {property}"))
        })
        .collect();
    let rows = file["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| DatabaseRow {
            id: id(&row["id"]),
            title: text(&row["title"]),
            icon: row["icon"].as_str().map(str::to_owned),
            position: row["position"].as_i64().unwrap(),
            version: row["version"].as_u64().unwrap(),
            created_at: millis(&row["created_at"]),
            created_by: id(&row["created_by"]),
            updated_at: millis(&row["updated_at"]),
            updated_by: id(&row["updated_by"]),
            has_content: row["has_content"].as_bool().unwrap(),
            values: serde_json::from_value(row["values"].clone()).unwrap(),
            hidden_links: BTreeMap::new(),
            preview: None,
        })
        .collect();
    let ctx = &file["ctx"];
    let ctx = QueryContext {
        user_id: id(&ctx["user_id"]),
        now: Timestamp::from_str(ctx["now"].as_str().unwrap()).unwrap(),
        time_zone: TimeZone::get(ctx["time_zone"].as_str().unwrap()).unwrap(),
        members: ctx["members"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(member, name)| (Id::from_str(member).unwrap(), text(name)))
            .collect(),
        related: file["related_pages"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(page, related)| (page.clone(), text(&related["title"])))
            .collect::<HashMap<_, _>>(),
    };
    Fixture {
        properties,
        rows,
        ctx,
        cases: file["cases"].as_array().unwrap().clone(),
    }
}

#[test]
fn search_uses_the_displayed_decimal_separator() {
    let mut f = load("search");
    let points = f.properties.iter().find(|p| p.name == "Points").unwrap();
    crate::search_rows(
        &mut f.rows,
        crate::RowSearch {
            text: "7,5",
            columns: &[points],
            people: &HashMap::new(),
            related_pages: &BTreeMap::new(),
            number_formats: &HashMap::new(),
            time_zone: &crate::TimeZone::UTC,
            tr: &|key| key.replace("1,234.5", "1.234,5"),
        },
    );
    assert_eq!(f.rows.len(), 1);
    assert_eq!(f.rows[0].title, "Review PR");
}

/// German sets `%` and `€` apart with a no-break space, which nobody types.
#[test]
fn search_finds_numbers_with_or_without_their_spaces() {
    use crate::{NumberConfig, NumberFormat, PropertyKind, RowSearch, TimeZone, search_rows};
    let f = load("search");
    let points = f.properties.iter().find(|p| p.name == "Points").unwrap();
    let german = |key: &str| match key {
        "1,234.5" => "1.234,5".to_owned(),
        "{symbol}{amount}" => "{amount} {symbol}".to_owned(),
        "{number}%" => "{number} %".to_owned(),
        _ => key.to_owned(),
    };
    let found = |config: NumberConfig, search: &str| {
        let mut points = points.clone();
        points.kind = PropertyKind::Number(config);
        let mut rows = f.rows.clone();
        search_rows(
            &mut rows,
            RowSearch {
                text: search,
                columns: &[&points],
                people: &HashMap::new(),
                related_pages: &BTreeMap::new(),
                number_formats: &HashMap::new(),
                time_zone: &TimeZone::UTC,
                tr: &german,
            },
        );
        rows.into_iter().map(|row| row.title).collect::<Vec<_>>()
    };
    let percent = NumberConfig {
        format: NumberFormat::Percent,
        ..Default::default()
    };
    let euro = NumberConfig {
        format: NumberFormat::Currency,
        currency: Some("EUR".to_owned()),
        ..Default::default()
    };
    for search in ["750 %", "750%", "750\u{a0}%"] {
        assert_eq!(found(percent.clone(), search), ["Review PR"], "{search:?}");
    }
    for search in ["7,50 €", "7,50€"] {
        assert_eq!(found(euro.clone(), search), ["Review PR"], "{search:?}");
    }
    assert!(found(percent, "751 %").is_empty());
}

/// Every case whose rows come out other than `expected_ids`, as `name: got [...]`.
fn failures(
    fixture: &Fixture,
    query: impl Fn(&Value) -> (FilterGroup, Vec<ViewSort>),
) -> Vec<String> {
    fixture
        .cases
        .iter()
        .filter_map(|case| {
            let (filter, sorts) = query(case);
            let got: Vec<String> = query_rows(
                fixture.rows.clone(),
                &fixture.properties,
                &filter,
                &sorts,
                &fixture.ctx,
            )
            .iter()
            .map(|row| row.id.to_string())
            .collect();
            let expected: Vec<String> =
                serde_json::from_value(case["expected_ids"].clone()).unwrap();
            (got != expected).then(|| format!("{}: got {got:?}", case["name"]))
        })
        .collect()
}

#[test]
fn the_filter_cases_pass() {
    let fixture = load("filter");
    assert!(fixture.cases.len() > 40, "the cases load");
    let failed = failures(&fixture, |case| {
        (
            serde_json::from_value(case["filter"].clone()).unwrap(),
            Vec::new(),
        )
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn invalid_rules_cannot_match_every_row() {
    use crate::{FilterOperator, FilterRule, ViewConfig, ViewType, agent};
    use serde_json::json;

    let f = load("filter");
    for (name, operator, value) in [
        ("Due", FilterOperator::Before, json!("typo")),
        ("Total", FilterOperator::Contains, json!("zz")),
        ("Latest", FilterOperator::Gt, json!(5)),
        ("Topics", FilterOperator::Before, json!("today")),
    ] {
        let property = agent::find_property(&f.properties, name).unwrap();
        let filter = FilterGroup::all(vec![FilterRule {
            property_id: property.id,
            operator,
            value: value.clone(),
        }]);
        let mut view = ViewConfig {
            filter,
            ..ViewConfig::default()
        };
        assert!(
            view.validate(ViewType::Table, &f.properties).is_err(),
            "{name}"
        );
        let rule = agent::AgentRule {
            property: name.into(),
            operator: operator.as_str(),
            value,
        };
        assert!(
            agent::filter(&f.properties, &[rule], &HashMap::new()).is_err(),
            "{name}"
        );
        assert!(
            query_rows(f.rows.clone(), &f.properties, &view.filter, &[], &f.ctx).is_empty(),
            "{name}"
        );
    }
}

#[test]
fn the_sort_cases_pass() {
    let fixture = load("sort");
    assert!(fixture.cases.len() > 10, "the cases load");
    let failed = failures(&fixture, |case| {
        (
            FilterGroup::default(),
            serde_json::from_value(case["sorts"].clone()).unwrap(),
        )
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn paged_sorts_return_every_row_in_fixture_order() {
    use crate::{PageRequest, query_page};

    let f = load("sort");
    for case in f.cases {
        let sorts: Vec<ViewSort> = serde_json::from_value(case["sorts"].clone()).unwrap();
        let expected = case["expected_ids"].as_array().unwrap();
        let mut cursor = None;
        for (index, id) in expected.iter().enumerate() {
            let page = query_page(
                f.rows.clone(),
                &f.properties,
                &FilterGroup::default(),
                &sorts,
                &f.ctx,
                PageRequest {
                    database_id: Id::nil(),
                    row_ids: None,
                    limit: 1,
                    cursor: cursor.as_deref(),
                    search: None,
                },
            )
            .unwrap();
            assert_eq!(page.count, expected.len());
            assert_eq!(page.rows.len(), 1);
            assert_eq!(page.rows[0].id.to_string(), *id, "{}", case["name"]);
            cursor = page.next_cursor;
            assert_eq!(cursor.is_some(), index + 1 < expected.len());
        }
    }
}

/// Pages of a search count and hold only its matches, and a cursor of another search, or of
/// the same text over other columns, is refused.
#[test]
fn a_page_searches_and_its_cursor_belongs_to_the_search() {
    use crate::{PageRequest, RowSearch, query_page, query_rows, search_rows};
    let f = load("search");
    let column = |name: &str| f.properties.iter().find(|p| p.name == name).unwrap();
    let (title, notes) = (column("Name"), column("Notes"));
    let (one, two) = ([title], [title, notes]);
    let (people, related, formats) = Default::default();
    let search = |text, columns| RowSearch {
        text,
        columns,
        people: &people,
        related_pages: &related,
        number_formats: &formats,
        time_zone: &f.ctx.time_zone,
        tr: &str::to_owned,
    };
    let everything = FilterGroup::default();
    let sorts = [ViewSort {
        property_id: title.id,
        direction: crate::SortDirection::Desc,
    }];
    let page = |search, cursor: Option<&str>| {
        query_page(
            f.rows.clone(),
            &f.properties,
            &everything,
            &sorts,
            &f.ctx,
            PageRequest {
                database_id: Id::nil(),
                row_ids: None,
                limit: 1,
                cursor,
                search,
            },
        )
    };
    let mut expected = query_rows(f.rows.clone(), &f.properties, &everything, &sorts, &f.ctx);
    let all = expected.len();
    search_rows(&mut expected, search("e", &one));
    assert!(
        expected.len() > 1 && expected.len() < all,
        "a search that narrows"
    );

    let first = page(Some(search("e", &one)), None).unwrap();
    let cursor = first.next_cursor.as_deref();
    assert!(cursor.is_some());
    let mut found = Vec::new();
    let mut next = Some(first);
    while let Some(read) = next {
        assert_eq!(read.count, expected.len());
        found.extend(read.rows.iter().map(|row| row.id));
        next = read
            .next_cursor
            .map(|cursor| page(Some(search("e", &one)), Some(&cursor)).unwrap());
    }
    assert_eq!(found, expected.iter().map(|r| r.id).collect::<Vec<_>>());

    let first = page(Some(search("e", &one)), None).unwrap().next_cursor;
    let cursor = first.as_deref();
    assert!(
        page(Some(search(" E ", &one)), cursor).is_ok(),
        "the same search"
    );
    assert!(page(Some(search("i", &one)), cursor).is_err());
    assert!(page(Some(search("e", &two)), cursor).is_err());
    assert!(page(None, cursor).is_err());
    // A blank search is none.
    let first = page(None, None).unwrap();
    assert_eq!(first.count, all);
    assert!(page(Some(search("  ", &one)), first.next_cursor.as_deref()).is_ok());
}

#[test]
fn chart_groups_keep_query_order_and_use_all_matching_rows() {
    use crate::chart::{Aggregate, ChartConfig};
    use serde_json::json;

    let f = load("filter");
    let id = |name| crate::agent::find_property(&f.properties, name).unwrap().id;
    let mut chart = ChartConfig {
        metric: Some(id("Points")),
        group_by: Some(id("Priority")),
        ..Default::default()
    };
    let mut rows = vec![f.rows[0].clone(); 54];
    for (index, row) in rows.iter_mut().enumerate() {
        row.values.clear();
        if index != 1 {
            row.values
                .insert(id("Priority").to_string(), json!("o_high"));
        }
        if index != 2 {
            row.values.insert(
                id("Points").to_string(),
                json!(if index == 0 { 0 } else { 2 }),
            );
        }
    }
    let high = Some("High".to_owned());
    assert_eq!(
        chart.points(&f.properties, &rows),
        [(high.clone(), 102.0), (None, 2.0)]
    );
    chart.aggregate = Aggregate::Average;
    assert_eq!(chart.points(&f.properties, &rows)[0].1, 102.0 / 52.0);
    chart.metric = None;
    assert_eq!(
        chart.points(&f.properties, &rows),
        [(high, 53.0), (None, 1.0)]
    );
    chart.group_by = Some(id("Status"));
    assert_eq!(
        chart.points(&f.properties, &rows),
        [(Some("Not started".into()), 54.0)]
    );
}

#[test]
fn chart_settings_round_trip_and_follow_visible_properties() {
    use crate::{
        DatabaseView, ViewConfig, ViewType,
        chart::{ChartConfig, ChartKind},
    };
    let f = load("filter");
    let properties = &f.properties;
    let points = crate::agent::find_property(properties, "Points").unwrap();
    let status = crate::agent::find_property(properties, "Status").unwrap();
    let mut view = ViewConfig::for_view(ViewType::Chart, properties);
    assert_eq!(view.chart.unwrap().metric, Some(points.id));
    let chart = ChartConfig {
        kind: ChartKind::Line,
        metric: Some(points.id),
        group_by: Some(status.id),
        ..Default::default()
    };
    view.chart = Some(chart);
    let (stored, readable) = DatabaseView::read_stored(
        Id::nil(),
        String::new(),
        "chart",
        serde_json::to_value(&view).unwrap(),
        0,
    );
    assert!(readable);
    assert_eq!(stored.config, view);
    let mut changed = properties.clone();
    changed.iter_mut().find(|p| p.id == points.id).unwrap().kind = crate::PropertyKind::Text;
    changed.retain(|p| p.id != status.id);
    let mut repaired = stored.config;
    repaired.repair(ViewType::Chart, &changed);
    assert_eq!(
        repaired.chart,
        Some(ChartConfig {
            kind: ChartKind::Line,
            ..Default::default()
        })
    );
    let mut copy = view.clone();
    let (a, b) = (Id::now_v7(), Id::now_v7());
    copy.remap(&HashMap::from([(points.id, a), (status.id, b)]));
    assert_eq!(copy.chart.unwrap().metric, Some(a));
    assert_eq!(copy.chart.unwrap().group_by, Some(b));
    view.set_shown(ViewType::Chart, properties, points, false);
    assert_eq!(view.chart.unwrap().metric, None);
    view.chart = Some(chart);
    assert_eq!(
        view.validate(ViewType::Chart, properties).unwrap_err(),
        "config.chart.metric"
    );
    view.repair(ViewType::Chart, properties);
    assert_eq!(view.chart.unwrap().metric, None);
    view.chart.as_mut().unwrap().group_by =
        Some(crate::agent::find_property(properties, "Due").unwrap().id);
    assert_eq!(
        view.validate(ViewType::Chart, properties).unwrap_err(),
        "config.chart.group_by"
    );
    view.repair(ViewType::Chart, properties);
    assert_eq!(view.chart.unwrap().group_by, None);
}

#[test]
fn board_columns_keep_their_order_and_membership() {
    let f = load("board");
    assert_eq!(f.cases.len(), 5);
    for case in f.cases {
        let mut config: crate::ViewConfig = serde_json::from_value(case["config"].clone()).unwrap();
        config.group_by = serde_json::from_value(case["group_by"].clone()).unwrap();
        config.repair(crate::ViewType::Board, &f.properties);
        let board = crate::board::columns(&config, &f.properties, &f.rows).unwrap();
        let groups = case["groups"].as_array().unwrap();
        for (columns, hidden) in [(&board.columns, false), (&board.hidden, true)] {
            let expected: Vec<_> = groups.iter().filter(|g| g["hidden"] == hidden).collect();
            assert_eq!(columns.len(), expected.len(), "{}", case["name"]);
            for (column, group) in columns.iter().zip(expected) {
                let ids: Vec<_> = column.rows.iter().map(|&i| f.rows[i].id).collect();
                assert_eq!(
                    serde_json::json!(column.group),
                    group["key"],
                    "{}",
                    case["name"]
                );
                assert_eq!(serde_json::json!(ids), group["ids"], "{}", case["name"]);
            }
        }
    }
}

/// Exercise the text a host can search using just the visible columns and resolved cells.
#[test]
fn search_uses_visible_cell_text() {
    use crate::{DatabaseView, Member, RelatedPage, RowSearch, search_rows, view_properties};
    let f = load("search");
    let people = f
        .ctx
        .members
        .into_iter()
        .map(|(id, name)| {
            (
                id,
                Member {
                    name,
                    email: String::new(),
                },
            )
        })
        .collect();
    let related = f
        .ctx
        .related
        .into_iter()
        .map(|(id, title)| {
            (
                id,
                RelatedPage {
                    title: if title.is_empty() {
                        "Untitled".into()
                    } else {
                        title
                    },
                    database_id: Id::nil(),
                    icon: None,
                    key: None,
                    href: None,
                },
            )
        })
        .collect();
    assert_eq!(f.cases.len(), 22);
    for case in f.cases {
        let spec = &case["view"];
        let (view, readable) = DatabaseView::read_stored(
            Id::nil(),
            String::new(),
            spec["type"].as_str().unwrap(),
            spec["config"].clone(),
            0,
        );
        assert!(readable);
        let columns = view_properties(&f.properties, &view);
        let mut rows = f.rows.clone();
        search_rows(
            &mut rows,
            RowSearch {
                text: case["search"].as_str().unwrap(),
                columns: &columns,
                people: &people,
                related_pages: &related,
                number_formats: &HashMap::new(),
                time_zone: &f.ctx.time_zone,
                tr: &str::to_owned,
            },
        );
        let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
        assert_eq!(
            serde_json::json!(ids),
            case["expected_ids"],
            "{}",
            case["name"]
        );
    }
}
