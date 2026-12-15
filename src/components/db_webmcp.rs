//! The page's agent tools for an agent in the person's browser (WebMCP): the app's MCP tools
//! for the database, row or page open, registered on `document.modelContext` by
//! [webmcp-rs](https://github.com/hauju/webmcp-rs)' Topcoat bridge, which forwards each call
//! as a JSON `POST` to `endpoint` inside the signed-in person's request.
//!
//! The app builds `tools` with `oxidt_notes_core::agent::PageScope` (which tools, which ids the
//! page fills in) from its MCP tools' descriptions and schemas, and its `endpoint` runs the
//! same functions its MCP tools run after `PageScope::arguments`. After a tool that changes
//! something answers, this component sends `oxidt-notes-changed` on `document`, and
//! `db_script` shows the page as it is now: the agent and the person share the screen.
//!
//! Optional: an app that does not install it needs no WebMCP dependency. Leaving the page ends
//! its tools (the page is replaced; the bridge's set goes with it).

use topcoat::{
    Result,
    context::Cx,
    view::{Unescaped, View, ViewExt, component, view},
};
use webmcp::{Tool, topcoat::webmcp_tools};

/// Wraps `registerTool` once, before the bridge registers, so that a tool not marked read-only
/// tells the page it changed something when it answers without an error.
const CHANGED: &str = r#"(() => {
  const mc = document.modelContext ?? navigator.modelContext;
  if (typeof mc?.registerTool !== "function" || mc.__oxidtNotes) return;
  const register = mc.registerTool.bind(mc);
  mc.registerTool = (tool, options) => register({
    ...tool,
    execute: async (args, more) => {
      const result = await tool.execute(args, more);
      if (!tool.annotations?.readOnlyHint && !result?.isError) {
        document.dispatchEvent(new CustomEvent("oxidt-notes-changed", { detail: { tool: tool.name } }));
      }
      return result;
    },
  }, options);
  mc.__oxidtNotes = true;
})();"#;

#[component]
pub async fn db_webmcp(cx: &Cx, endpoint: &str, tools: &[Tool]) -> Result<impl View> {
    Ok(view! {
        <script>(Unescaped::new_unchecked(CHANGED))</script>
        webmcp_tools(tools: tools, endpoint: endpoint)
    }
    .boxed())
}
