//! Tools scoped to the page a person has open, for an agent in their browser (WebMCP): the
//! same tools as a server's MCP, fewer of them, with the open database, row or page filled in
//! so the agent needs no ids or `list_tree`. Pure: the app renders the tools and, on each call,
//! lets [`PageScope::arguments`] fill in and check the ids before running the same function
//! its MCP tool runs.

use serde_json::{Map, Value, json};

use crate::Id;

/// The page a person has open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageScope {
    /// A database's views.
    Database(Id),
    /// A row of a database, open as a page.
    Row { database: Id, row: Id },
    /// A page.
    Page(Id),
}

/// One tool on the page: its name and the arguments the page fills in (left out of its schema).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedTool {
    pub name: &'static str,
    pub filled: &'static [&'static str],
}

const fn tool(name: &'static str, filled: &'static [&'static str]) -> ScopedTool {
    ScopedTool { name, filled }
}

impl PageScope {
    /// The tools this page offers, by the names of the MCP tools they are.
    #[must_use]
    pub fn tools(self) -> Vec<ScopedTool> {
        match self {
            Self::Database(_) => vec![
                tool("describe_database", &["database_id"]),
                tool("query_rows", &["database_id"]),
                tool("write_row", &["database_id"]),
                tool("edit_property", &["database_id"]),
                tool("edit_view", &["database_id"]),
                tool("read_page", &[]),
                tool("history", &[]),
                tool("delete", &["database_id"]),
                tool("trash", &[]),
            ],
            Self::Row { .. } => vec![
                tool("describe_database", &["database_id"]),
                tool("read_page", &["page_id"]),
                tool("write_row", &["database_id", "row_id"]),
                tool("write_page", &["page_id"]),
                tool("history", &["page_id"]),
                tool("delete", &["database_id", "id", "kind"]),
                tool("trash", &[]),
            ],
            Self::Page(_) => vec![
                tool("read_page", &["page_id"]),
                tool("write_page", &["page_id"]),
                tool("history", &["page_id"]),
                tool("delete", &["database_id", "id", "kind"]),
                tool("trash", &[]),
            ],
        }
    }

    /// What a tool's description adds on this page, in one short sentence.
    #[must_use]
    pub const fn note(self) -> &'static str {
        match self {
            Self::Database(_) => "It acts on the database open on this page; no database_id.",
            Self::Row { .. } => "It acts on the row open on this page; no ids.",
            Self::Page(_) => "It acts on the page open on this page; no ids.",
        }
    }

    /// `schema` (a tool's input JSON Schema) without the arguments the page fills in.
    #[must_use]
    pub fn schema(self, name: &str, mut schema: Value) -> Value {
        let filled = self
            .tools()
            .into_iter()
            .find(|tool| tool.name == name)
            .map_or(&[][..], |tool| tool.filled);
        if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
            for key in filled {
                properties.remove(*key);
            }
            // Refused by `arguments`.
            if name == "trash" {
                properties.remove("purge");
                properties.remove("confirm");
            }
        }
        if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
            required.retain(|key| !key.as_str().is_some_and(|key| filled.contains(&key)));
        }
        schema
    }

    /// A call's arguments with the page's ids filled in: `Err` names the tool when this page
    /// does not offer it, or when the agent passed an id of something else.
    pub fn arguments(self, name: &str, arguments: Value) -> Result<Map<String, Value>, String> {
        let Some(tool) = self.tools().into_iter().find(|tool| tool.name == name) else {
            return Err(format!("{name} is not offered on this page."));
        };
        let mut arguments = match arguments {
            Value::Object(map) => map,
            Value::Null => Map::new(),
            _ => return Err("Pass the arguments as an object.".to_owned()),
        };
        let (database, row, page) = match self {
            Self::Database(database) => (Some(database), None, None),
            Self::Row { database, row } => (Some(database), Some(row), None),
            Self::Page(page) => (None, None, Some(page)),
        };
        let fill = |key: &str| -> Option<Value> {
            match key {
                "database_id" => database.map(|id| json!(id.to_string())),
                "row_id" => row.map(|id| json!(id.to_string())),
                "page_id" | "id" => row.or(page).map(|id| json!(id.to_string())),
                "kind" => Some(json!(if row.is_some() { "row" } else { "page" })),
                _ => None,
            }
        };
        for key in tool.filled {
            let Some(value) = fill(key) else { continue };
            match arguments.get(*key) {
                Some(given) if given != &value && !given.is_null() => {
                    return Err(format!(
                        "{name}: {key} is the one open on this page; leave it out."
                    ));
                }
                _ => {
                    arguments.insert((*key).to_owned(), value);
                }
            }
        }
        // On a database page only what is in this database can go, or the database itself. A
        // page would be another one: its id was not checked against anything.
        if let (Self::Database(database), "delete") = (self, name) {
            let text = |key: &str| arguments.get(key).and_then(Value::as_str).map(str::trim);
            match text("kind") {
                Some("database") if text("id") != Some(&database.to_string()) => {
                    return Err(
                        "delete: on this page only this database can be deleted.".to_owned()
                    );
                }
                Some("page") => {
                    return Err("delete: open the page to delete it.".to_owned());
                }
                _ => {}
            }
        }
        // It cannot be undone, and the trash holds more than this page.
        if name == "trash" && arguments.get("purge").is_some_and(|id| !id.is_null()) {
            return Err("trash: a person deletes for good, in the trash.".to_owned());
        }
        Ok(arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_offers_its_tools_without_their_ids() {
        let (database, row, page) = (Id::now_v7(), Id::now_v7(), Id::now_v7());
        let names = |scope: PageScope| scope.tools().iter().map(|t| t.name).collect::<Vec<_>>();
        assert!(names(PageScope::Database(database)).contains(&"query_rows"));
        assert!(!names(PageScope::Database(database)).contains(&"list_tree"));
        assert!(!names(PageScope::Page(page)).contains(&"query_rows"));
        assert!(names(PageScope::Row { database, row }).contains(&"write_row"));

        let schema = json!({
            "type": "object",
            "properties": { "database_id": { "type": "string" }, "filter": {} },
            "required": ["database_id"],
        });
        assert_eq!(
            PageScope::Database(database).schema("query_rows", schema),
            json!({ "type": "object", "properties": { "filter": {} }, "required": [] })
        );
    }

    #[test]
    fn a_call_gets_the_page_ids_and_refuses_others() {
        let (database, row, page) = (Id::now_v7(), Id::now_v7(), Id::now_v7());
        let filled = PageScope::Database(database)
            .arguments("query_rows", json!({ "limit": 5 }))
            .unwrap();
        assert_eq!(filled["database_id"], json!(database.to_string()));
        assert_eq!(filled["limit"], json!(5));
        let other = PageScope::Database(database)
            .arguments(
                "query_rows",
                json!({ "database_id": Id::now_v7().to_string() }),
            )
            .unwrap_err();
        assert_eq!(
            other,
            "query_rows: database_id is the one open on this page; leave it out."
        );
        assert_eq!(
            PageScope::Page(page)
                .arguments("query_rows", json!({}))
                .unwrap_err(),
            "query_rows is not offered on this page."
        );
        let delete = PageScope::Row { database, row }
            .arguments("delete", json!({}))
            .unwrap();
        assert_eq!(delete["kind"], json!("row"));
        assert_eq!(delete["id"], json!(row.to_string()));
        assert_eq!(delete["database_id"], json!(database.to_string()));
        let page_delete = PageScope::Page(page)
            .arguments("delete", json!({ "confirm": true }))
            .unwrap();
        assert_eq!(page_delete["kind"], json!("page"));
        assert_eq!(page_delete["id"], json!(page.to_string()));
        assert!(
            PageScope::Database(database)
                .arguments(
                    "delete",
                    json!({ "kind": "database", "id": Id::now_v7().to_string() })
                )
                .is_err()
        );
        // A page is never what is open on a database page, so none can be deleted there.
        for kind in ["page", " page "] {
            assert!(
                PageScope::Database(database)
                    .arguments(
                        "delete",
                        json!({ "kind": kind, "id": page.to_string(), "confirm": true })
                    )
                    .is_err()
            );
        }
        // The same for a database named with a space, which the tool itself trims.
        assert!(
            PageScope::Database(database)
                .arguments(
                    "delete",
                    json!({ "kind": " database", "id": Id::now_v7().to_string() })
                )
                .is_err()
        );
        // Deleting for good is for a person: no page's trash tool purges.
        for scope in [
            PageScope::Database(database),
            PageScope::Row { database, row },
            PageScope::Page(page),
        ] {
            assert!(
                scope
                    .arguments(
                        "trash",
                        json!({ "purge": page.to_string(), "confirm": true })
                    )
                    .is_err()
            );
            assert!(
                scope
                    .arguments("trash", json!({ "restore": page.to_string() }))
                    .is_ok()
            );
        }
    }
}
