//! The path an app takes on a read: stored values in, rollups and formulas filled, text out.

use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    ComputeInput, DatabaseRow, ExportRow, Id, Property, RelatedPage, RollupTarget, TimestampMillis,
    cell_text, compute,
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
    let nobody = Id::nil();
    DatabaseRow {
        id: Id::now_v7(),
        title: title.to_owned(),
        icon: None,
        position: 0,
        version: 0,
        created_at: TimestampMillis::from_millis(0),
        created_by: nobody,
        updated_at: TimestampMillis::from_millis(0),
        updated_by: nobody,
        has_content: false,
        values: values
            .iter()
            .map(|(id, value)| (id.to_string(), value.clone()))
            .collect(),
        hidden_links: BTreeMap::new(),
        preview: None,
    }
}

#[test]
fn a_formula_reads_a_rollup_over_related_rows() {
    let items_db = Id::now_v7();

    let price = property("Price", "number", json!({}));
    let item_properties = vec![property("Name", "title", json!({})), price.clone()];
    let items = [
        row("Pen", &[(price.id, json!(2.5))]),
        row("Ink", &[(price.id, json!(7.5))]),
        row("Unlinked", &[(price.id, json!(100))]),
    ];

    let relation = property("Items", "relation", json!({ "database_id": items_db }));
    let total = property(
        "Total",
        "rollup",
        json!({
            "relation_property_id": relation.id,
            "target_property_id": price.id,
            "function": "sum",
        }),
    );
    let with_tax = property(
        "With tax",
        "formula",
        json!({ "expression": "prop(\"Total\") * 2" }),
    );
    let properties = vec![
        property("Order", "title", json!({})),
        relation.clone(),
        total.clone(),
        with_tax.clone(),
    ];
    let mut orders = vec![
        row("A-1", &[(relation.id, json!([items[0].id, items[1].id]))]),
        row("A-2", &[]),
    ];

    let related_pages: BTreeMap<String, RelatedPage> = items
        .iter()
        .map(|item| {
            let page = RelatedPage {
                title: item.title.clone(),
                icon: None,
                database_id: items_db,
                key: None,
                href: None,
            };
            (item.id.to_string(), page)
        })
        .collect();
    let item_rows: HashMap<String, DatabaseRow> = items
        .iter()
        .map(|item| (item.id.to_string(), item.clone()))
        .collect();
    let no_links = BTreeMap::new();
    let targets = HashMap::from([(
        items_db,
        RollupTarget {
            properties: &item_properties,
            rows: &item_rows,
            related_pages: &no_links,
        },
    )]);
    let people = HashMap::new();
    compute(
        &properties,
        &mut orders,
        &ComputeInput {
            tz: "Europe/Berlin",
            people: &people,
            related_pages: &related_pages,
            targets: &targets,
        },
    );

    let value =
        |row: &DatabaseRow, property: &Property| row.values.get(&property.id.to_string()).cloned();
    assert_eq!(value(&orders[0], &total), Some(json!(10.0)));
    assert_eq!(value(&orders[0], &with_tax), Some(json!(20.0)));
    // No links: the sum of nothing is 0, as in a spreadsheet.
    assert_eq!(value(&orders[1], &total), Some(json!(0.0)));

    let export = ExportRow::new(&properties, &orders[0], &related_pages, &Default::default());
    let names = HashMap::new();
    assert_eq!(cell_text(&relation, &export, &names), "Pen, Ink");
    assert_eq!(cell_text(&total, &export, &names), "10");
}

/// Time the in-memory part of a view read, excluding row loading and fixture setup.
#[test]
#[ignore = "a benchmark; run it with --release --ignored --nocapture"]
fn scale_view_read() {
    use oxidt_notes_core::{
        FilterGroup, FilterOperator, FilterRule, PageRequest, QueryContext, SortDirection,
        ViewSort, formula, query_page,
    };
    use std::time::Instant;

    let db = Id::now_v7();
    let price = property("Price", "number", json!({}));
    let items: Vec<_> = (1..=100)
        .map(|n| row(&format!("Item {n}"), &[(price.id, json!(n))]))
        .collect();
    let relation = property("Items", "relation", json!({"database_id": db}));
    let rollup = |name, function: &str| {
        property(
            name,
            "rollup",
            json!({
                "relation_property_id": relation.id, "target_property_id": price.id, "function": function,
            }),
        )
    };
    let total = rollup("Total", "sum");
    let max = rollup("Highest", "max");
    let filter = FilterGroup::all(vec![FilterRule {
        property_id: total.id,
        operator: FilterOperator::Gt,
        value: json!(200),
    }]);
    let mut properties = vec![
        property("Order", "title", json!({})),
        relation.clone(),
        total,
        max,
    ];
    for (name, expression) in [
        ("Tax", r#"prop("Total") * 0.19"#),
        ("Gross", r#"prop("Total") + prop("Tax")"#),
        ("Large", r#"prop("Gross") > 300"#),
        ("Shipping", r#"if(prop("Large"), 0, 5)"#),
        (
            "Due",
            r#"prop("Gross") + prop("Shipping") - prop("Highest")"#,
        ),
    ] {
        let candidate = property(name, "formula", json!({ "expression": expression }));
        properties.push(formula::checked(&properties, candidate).unwrap());
    }
    let due = properties.last().unwrap().id;
    let sorts = [ViewSort {
        property_id: due,
        direction: SortDirection::Desc,
    }];
    let ctx = QueryContext {
        user_id: Id::nil(),
        now: jiff::Timestamp::UNIX_EPOCH,
        time_zone: jiff::tz::TimeZone::UTC,
        members: HashMap::new(),
        related: HashMap::new(),
    };
    let target = RollupTarget {
        properties: &[price],
        rows: &items
            .iter()
            .map(|r| (r.id.to_string(), r.clone()))
            .collect(),
        related_pages: &BTreeMap::new(),
    };
    let input = ComputeInput {
        tz: "UTC",
        people: &HashMap::new(),
        related_pages: &BTreeMap::new(),
        targets: &HashMap::from([(db, target)]),
    };
    let request = PageRequest {
        database_id: Id::now_v7(),
        row_ids: None,
        limit: 50,
        cursor: None,
        search: None,
    };
    for count in [1_000, 5_000] {
        let orders: Vec<_> = (0..count)
            .map(|i| {
                let links: Vec<_> = (0..4)
                    .map(|j| items[(i * 37 + j) % items.len()].id)
                    .collect();
                row(&format!("Order {i}"), &[(relation.id, json!(links))])
            })
            .collect();
        let mut compute_times = Vec::new();
        let mut query_times = Vec::new();
        let key = due.to_string();
        for _ in 0..20 {
            let mut rows = orders.clone();
            let start = Instant::now();
            compute(&properties, &mut rows, &input);
            compute_times.push(start.elapsed());
            assert!(rows.iter().all(|r| r.values[&key].is_number()));
            let start = Instant::now();
            let page = query_page(rows, &properties, &filter, &sorts, &ctx, request).unwrap();
            query_times.push(start.elapsed());
            // 51 of the 100 different four-item orders total more than 200.
            assert_eq!(page.count, count * 51 / 100);
            assert_eq!(page.rows.len(), request.limit);
            assert!(page.next_cursor.is_some());
            assert!(
                page.rows
                    .windows(2)
                    .all(|pair| pair[0].values[&key].as_f64() >= pair[1].values[&key].as_f64())
            );
        }
        for (stage, mut times) in [("compute", compute_times), ("first page", query_times)] {
            times.sort_unstable();
            println!(
                "{count} rows, {stage}: p50 {:.2?}, p95 {:.2?}",
                times[9], times[18]
            );
        }
    }
}
