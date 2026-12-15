//! WebMCP: the agent tools of the page a person has open, for an agent in their browser.
//! `db_webmcp` registers them (`agent::page_tools`); each call comes back here as a JSON
//! `POST` to `/page-tools` with the page's scope in the query, and runs the MCP tool's own
//! function (`agent::call_on_page`).

use oxidt_notes_core::{Id, agent::PageScope};
use topcoat::{
    Result,
    context::Cx,
    router::{content::Json, query_params, route},
};
use webmcp::{ToolResult, topcoat::ToolCall};

use crate::agent;

#[query_params(error = bad_request)]
struct Scope {
    database: Option<Id>,
    row: Option<Id>,
    page: Option<Id>,
}

/// Where a page's tools are called, with its scope.
pub fn endpoint(scope: PageScope) -> String {
    match scope {
        PageScope::Database(database) => format!("/page-tools?database={database}"),
        PageScope::Row { database, row } => format!("/page-tools?database={database}&row={row}"),
        PageScope::Page(page) => format!("/page-tools?page={page}"),
    }
}

#[route(POST "/page-tools")]
pub async fn page_tool_call(cx: &Cx, Json(call): Json<ToolCall>) -> Result<Json<ToolResult>> {
    let scope = query_params::<Scope>(cx)?;
    let scope = match (scope.database, scope.row, scope.page) {
        (Some(database), Some(row), None) => PageScope::Row { database, row },
        (Some(database), None, None) => PageScope::Database(database),
        (None, None, Some(page)) => PageScope::Page(page),
        _ => return Ok(Json(ToolResult::error("This page offers no tools."))),
    };
    Ok(Json(
        agent::call_on_page(scope, &call.name, call.arguments).await,
    ))
}
