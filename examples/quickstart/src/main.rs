//! Run `just quickstart` to build a standalone GenUI report from Notes rows.
#[cfg(feature = "ask")]
mod ask;

use oxidt_genui::{INTERACTIONS, Registry, STYLESHEET, topcoat::composition_card};
use oxidt_notes_core::{
    DatabaseRow, Id, Property, PropertyKind, TimestampMillis, cell_display, chart::ChartConfig,
};
use serde_json::{Value, json};
use topcoat::{context::Cx, view::ViewExt};

const TASK: Id = Id::from_u128(1);
const TEAM: Id = Id::from_u128(2);
const DAY: Id = Id::from_u128(3);
const HOURS: Id = Id::from_u128(4);

const DEFAULT_CARDS: [&str; 4] = [
    r#"Figures("Week totals", hours, tasks, teams) from "/totals""#,
    r#"Line("Daily effort", day, hours) from "/daily""#,
    r#"Bar("Team workload", team, hours) from "/teams""#,
    r#"Table("Work log", task, team, day, hours) from "/tasks""#,
];

fn data(rows: &[DatabaseRow]) -> Value {
    let properties = [
        (TASK, "Task", PropertyKind::Title),
        (TEAM, "Team", PropertyKind::Text),
        (DAY, "Day", PropertyKind::Text),
        (HOURS, "Hours", PropertyKind::Number(Default::default())),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (id, name, kind))| Property {
        id,
        name: name.into(),
        kind,
        position: i as i64,
    })
    .collect::<Vec<_>>();

    // Notes groups and sums the work log. GenUI takes a label and a number per point.
    let series = |group| {
        ChartConfig {
            metric: Some(HOURS),
            group_by: Some(group),
            ..Default::default()
        }
        .points(&properties, rows)
    };
    let days = series(DAY);
    let mut teams = series(TEAM);
    teams.sort_by(|a, b| b.1.total_cmp(&a.1));
    let points = |key: &str, values: Vec<(Option<String>, f64)>| {
        values
            .into_iter()
            .map(|(name, hours)| json!({ (key):name, "hours":hours.to_string() }))
            .collect::<Vec<_>>()
    };
    let teams = points("team", teams);
    let hours_key = HOURS.to_string();
    let hours: f64 = rows
        .iter()
        .filter_map(|row| row.values.get(&hours_key)?.as_f64())
        .sum();

    // Show the same property names and cell labels as a Notes table.
    let (people, pages, formats) = Default::default();
    let log: Vec<Value> = rows
        .iter()
        .map(|row| {
            properties
                .iter()
                .map(|p| {
                    (
                        p.name.to_lowercase(),
                        Value::String(cell_display(p, row, &people, &pages, &formats).words()),
                    )
                })
                .collect()
        })
        .collect();
    json!({
        "totals": {"hours": hours.to_string(), "tasks": rows.len(), "teams": teams.len()},
        "daily": points("day", days), "teams": teams, "leader": teams.first(), "tasks": log,
    })
}

async fn render(layout: &str, data: &Value) -> Result<String, String> {
    let report = Registry::default()
        .resolve(layout, data)
        .map_err(|e| e.to_string())?;
    let cx = Cx::new();
    let card = composition_card(&cx, report, str::to_owned, str::to_owned);
    Ok(card
        .single()
        .await
        .expect("render GenUI layout")
        .render(&cx))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&target)?;
    let data = data(&sample());
    #[cfg(feature = "ask")]
    if std::env::args().nth(1).as_deref() == Some("--ask") {
        return ask::serve(data, &target).await;
    }
    let mut cards = String::new();
    for layout in DEFAULT_CARDS {
        cards.push_str(&render(layout, &data).await.expect("bind sample data"));
    }
    // Only the renderer's escaped output and the crate's bundled assets go into the page.
    let css = include_str!("report.css");
    let html = format!(
        r#"<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Launch week · Oxidt Notes</title>
<style>{STYLESHEET}{css}</style>
<main>
  <header><small>Oxidt Notes / GenUI</small><h1>Launch week</h1></header>
  {cards}
</main>
<script type="module">{INTERACTIONS}
enhance(document.querySelector("main"));</script></html>"#
    );
    let path = target.join("quickstart.html");
    std::fs::write(&path, html)?;
    println!("Open file://{}", path.display());
    Ok(())
}

// Replace these sample rows with a database read in your own app.
fn sample() -> Vec<DatabaseRow> {
    [
        ("Mon", "Product", "Plan the release", 3),
        ("Mon", "Design", "Review icons", 2),
        ("Tue", "Engineering", "Build checkout", 8),
        ("Tue", "Content", "Draft release notes", 3),
        ("Wed", "Design", "Polish onboarding", 5),
        ("Wed", "Product", "Run user interviews", 3),
        ("Thu", "Engineering", "Test billing", 9),
        ("Thu", "Support", "Rehearse the demo", 5),
        ("Fri", "Content", "Publish the guide", 3),
        ("Fri", "Support", "Triage feedback", 4),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (day, team, title, hours))| DatabaseRow {
        id: Id::from_u128(100 + i as u128),
        title: title.into(),
        values: [
            (DAY.to_string(), day.into()),
            (TEAM.to_string(), team.into()),
            (HOURS.to_string(), hours.into()),
        ]
        .into(),
        position: i as i64,
        icon: None,
        version: 0,
        created_at: TimestampMillis::from_millis(0),
        created_by: Id::nil(),
        updated_at: TimestampMillis::from_millis(0),
        updated_by: Id::nil(),
        has_content: false,
        hidden_links: Default::default(),
        preview: None,
    })
    .collect()
}

/// Cargo ignores a `[patch]` whose key is not the dependency's source, with only a warning.
#[test]
fn the_readme_patches_the_git_dependency() {
    let manifest = include_str!("../Cargo.toml");
    let (_, rest) = manifest.split_once("oxidt-genui = { git = \"").unwrap();
    let (git, _) = rest.split_once('"').unwrap();
    assert!(include_str!("../../../README.md").contains(&format!("[patch.\"{git}\"]")));
}

#[test]
fn both_charts_account_for_every_hour_in_the_log() {
    let data = data(&sample());
    for name in ["teams", "daily"] {
        let hours: f64 = data[name]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["hours"].as_str().unwrap().parse::<f64>().unwrap())
            .sum();
        assert_eq!(hours.to_string(), data["totals"]["hours"]);
    }
    assert_eq!(data["leader"], json!({"team":"Engineering","hours":"17"}));
}
