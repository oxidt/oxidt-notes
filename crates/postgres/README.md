# oxidt-notes-postgres

Postgres storage for oxidt-notes: pages, databases, rows, links, version history and
trash. The rules are `oxidt-notes-core`'s; this crate stores what it accepted.

```rust
// One notes space per team, each in its own schema of the app's database.
let notes = oxidt_notes_postgres::open(&database_url, "notes_acme", 3).await?;

let page = actor::scope("claude-code (agent)", async {
    let key = Key { key: "standup-2026-12-17", request: &tag };
    store::create_page_once(&notes, None, "Standup", "…", Some(key)).await
})
.await?;

let new = changes::since(&notes, last_cursor, 50).await?;
```

What several writers at once can rely on:

- **One write at a time per space**, in one transaction with its history
  (`store::write`). A write that names an old revision changes nothing.
- **Creates can be sent again** with a `keys::Key`: the second call returns what the first
  made. Keys belong to their actor and last 30 days.
- **`changes::since(cursor)`** lists what changed, in commit order, with who did it. The
  newest 10,000 changes are kept; `missed` says when a cursor is older than that.
- **`actor::scope`** names the writer. The app decides who that is.

Not here, and up to the app: accounts, who may open which space, and who may delete for
good. `examples/demo` shows the MCP tools on top.

Each space has its own pool because the schema is a connection setting, so it cannot go
through a pooler in transaction mode (PgBouncer). Keep `connections` small.
