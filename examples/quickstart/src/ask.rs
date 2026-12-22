//! Let a local model compose a read-only dashboard. Only field names and the question
//! go to llama.cpp. GenUI binds the chosen layout to the Notes data in Rust.
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::Html,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::{io, path::Path};
use tokio::process::Command;

const MODEL: &str = "Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF:Q4_K_M";
const QUESTION: &str =
    "Show me which team spent the most time this week and compare daily workloads.";
const VIEWS: [&str; 7] = [
    r#"Figures("Team with most hours", team, hours) from "/leader""#,
    r#"Figures("Week totals", hours, tasks, teams) from "/totals""#,
    r#"Line("Hours by day", day, hours) from "/daily""#,
    r#"Bar("Hours by day", day, hours) from "/daily""#,
    r#"Bar("Hours by team", team, hours) from "/teams""#,
    r#"Table("Team rankings", team, hours) from "/teams""#,
    r#"Table("Work log", task, team, day, hours) from "/tasks""#,
];

// Generate the decoding grammar from the same cards shown in the instructions.
// This leaves the choice, ordering and arrangement to the model, with no free text.
async fn generate(question: &str, data: &Value) -> Result<Value, String> {
    let choices = VIEWS.map(|view| json!(view).to_string()).join(" | ");
    let grammar = format!(
        r#"root ::= "Unavailable" | ("Row" | "Stack") " {{ " card (" " card){{0,3}} " }}"
card ::= {choices}"#
    );
    let system = format!("You only have tasks, teams, weekdays and hours worked. For unrelated questions return Unavailable. For a relevant question write a GenUI dashboard. One view for EACH requested metric. Stack views vertically or show a Row side by side. Do not repeat views. Use ONLY these allowed views:
{}
Examples:
Request: I want a top team snapshot next to a daily trend
Row {{ {} {} }}
Request: show a bar chart for each team
Stack {{ {} }}
Request: weekly totals and task list
Stack {{ {} {} }}
Request: Give me all the tasks as a table
Stack {{ {} }}
Request: What are our expenses?
Unavailable", VIEWS.join("\n"), VIEWS[0], VIEWS[2], VIEWS[4], VIEWS[1], VIEWS[6], VIEWS[6]);
    let result = Command::new("llama-completion")
        .args([
            "-hf",
            MODEL,
            "--offline",
            "-cnv",
            "-st",
            "--no-display-prompt",
            "--no-warmup",
            "-c",
            "2048",
            "-n",
            "180",
            "--temp",
            "0",
            "--grammar",
            &grammar,
            "-sys",
            &system,
            "-p",
            question,
        ])
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("Could not run llama-completion. {e}"))?;
    if !result.status.success() {
        eprintln!("{}", String::from_utf8_lossy(&result.stderr));
        return Err("Local generation failed. Check the llama.cpp model cache.".into());
    }
    let text = String::from_utf8_lossy(&result.stdout);
    let layout = text.trim().trim_end_matches("[end of text]").trim();
    if layout == "Unavailable" {
        return Err("Try a question about tasks, teams or hours in the work log.".into());
    }
    let html = super::render(layout, data).await?;
    Ok(json!({"layout":layout,"html":html}))
}

async fn ask(
    State(data): State<Value>,
    Json(question): Json<String>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let question = question.trim();
    if question.is_empty() || question.chars().count() > 400 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Enter a question of up to 400 characters.".into(),
        ));
    }
    generate(question, &data)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, e))
}

pub async fn serve(data: Value, target: &Path) -> io::Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3102").await?;
    let initial = generate(QUESTION, &data).await.map_err(io::Error::other)?;
    let page = include_str!("ask.html")
        .replace("/* GENUI CSS */", oxidt_genui::STYLESHEET)
        .replace("/* REPORT CSS */", include_str!("report.css"))
        .replace("/* GENUI JS */", oxidt_genui::INTERACTIONS)
        .replace("{{question}}", QUESTION)
        .replace(
            "/* INITIAL */",
            &initial.to_string().replace('<', "\\u003c"),
        );
    std::fs::write(target.join("ask.html"), &page)?;
    let app = Router::new()
        .route("/", get(async move || Html(page)))
        .route("/ask", post(ask))
        .with_state(data);
    println!("Open http://127.0.0.1:3102");
    axum::serve(listener, app).await
}

#[tokio::test]
async fn every_choice_binds_to_the_sample() {
    let data = super::data(&super::sample());
    for view in VIEWS {
        super::render(view, &data).await.unwrap();
    }
    assert!(
        super::render(r#"Bar("Made up", name, salary) from "/tasks""#, &data)
            .await
            .is_err()
    );
}
