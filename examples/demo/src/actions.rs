//! The database form POSTs. Each one validates with oxidt-notes-core, writes through `store`,
//! and redirects back to the database page; a refused input comes back as `?error=`. The
//! title and cell routes also answer `db_script`, which asks for JSON: `{}` when saved, or
//! `{"error": …}` when refused.

use oxidt_notes_core::{
    DatabaseView, FilterNode, FilterOperator, FilterRule, Id, MAX_SORTS, MAX_VIEWS, PropertyKind,
    RelationConfig, SortDirection, ViewConfig, ViewType, chart::ChartConfig, filter_value_in,
    filter_value_kind, formula, number_config, parse_value, refusal, relations, rollups, tree,
    value_from_form_in, value_tag,
};
use std::collections::{BTreeMap, HashMap};

use serde_json::json;
use topcoat::{
    Result,
    context::Cx,
    router::{
        content::{Form, Json},
        error::{RouterErrorExt, SeeOther, see_other},
        header, path_param,
        request::headers,
        response::{IntoResponse, Response},
        route,
    },
};

use crate::components::db_field::{field_name, has_field};
use crate::components::notes_text::{number_style, t, time_zone};
use crate::edits::{self, Edited};
use crate::links::{self, Outcome};
use crate::{pool, store};

path_param!(pub db_id: Id else not_found);
path_param!(item_id: Id else not_found);
path_param!(property_id: Id else not_found);
path_param!(view_id: Id else not_found);

/// Why a row form was not saved when the row changed since it was opened.
pub const STALE_ROW: &str = "This row changed since you opened it, so nothing was saved. \
    What you typed is below: Save row again to replace the changes.";

/// The submitted fields, in order; a name can repeat (ticked options, a date's two ends).
type Fields = Form<Vec<(String, String)>>;

pub fn one<'a>(fields: &'a [(String, String)], name: &str) -> &'a str {
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map_or("", |(_, value)| value.trim())
}

fn all<'a>(fields: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    fields
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .collect()
}

/// Return to the same database with its temporary search and the selected view.
fn back_to(cx: &Cx, db: Id) -> String {
    at_view(cx, db, None)
}

fn at_view(cx: &Cx, db: Id, selected: Option<Id>) -> String {
    let path = format!("/db/{db}");
    let from = headers(cx)
        .get(header::REFERER)
        .and_then(|referrer| referrer.to_str().ok())
        .and_then(|referrer| url::Url::parse(referrer).ok())
        .filter(|referrer| referrer.path() == path);
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    let mut view = selected;
    if let Some(from) = from {
        for (key, value) in from.query_pairs() {
            match key.as_ref() {
                "view" if view.is_none() => view = value.parse().ok(),
                "search" if !value.trim().is_empty() => {
                    query.append_pair("search", &value);
                }
                _ => {}
            }
        }
    }
    if let Some(view) = view {
        query.append_pair("view", &view.to_string());
    }
    let query = query.finish();
    if query.is_empty() {
        path
    } else {
        format!("{path}?{query}")
    }
}

fn back(cx: &Cx, db: Id) -> SeeOther {
    see_other(back_to(cx, db))
}

/// Back to `path` with `message` shown at the top.
pub fn refused_at(path: &str, message: &str) -> SeeOther {
    let message: String = url::form_urlencoded::byte_serialize(message.as_bytes()).collect();
    let join = if path.contains('?') { '&' } else { '?' };
    see_other(format!("{path}{join}error={message}"))
}

/// Back to `path` with `message` shown at the top as a notice, not an error: something
/// changed underneath, which is no one's mistake.
pub fn noticed_at(path: &str, message: &str) -> SeeOther {
    let message: String = url::form_urlencoded::byte_serialize(message.as_bytes()).collect();
    let join = if path.contains('?') { '&' } else { '?' };
    see_other(format!("{path}{join}notice={message}"))
}

/// What a move to the trash says: what went, in a sentence. `inside` counts the pages and
/// databases under a page, `rows` a database's rows.
pub fn moved_words(
    tr: &dyn Fn(&str) -> String,
    title: &str,
    inside: usize,
    rows: Option<usize>,
) -> String {
    let title = if title.trim().is_empty() {
        tr("Untitled")
    } else {
        title.trim().to_owned()
    };
    let (template, n) = match (rows, inside) {
        (Some(0), _) | (None, 0) => ("Moved “{title}” to the trash.", 0),
        (Some(1), _) => ("Moved “{title}” and its row to the trash.", 1),
        (Some(n), _) => ("Moved “{title}” and its {n} rows to the trash.", n),
        (None, 1) => (
            "Moved “{title}” and the page or database inside it to the trash.",
            1,
        ),
        (None, n) => (
            "Moved “{title}” and the {n} pages and databases inside it to the trash.",
            n,
        ),
    };
    tr(template)
        .replace("{n}", &n.to_string())
        .replace("{title}", &title)
}

/// Back to `path` after a move to the trash: `words` (see `moved_words`) with Undo, which
/// restores the batch whose root is `id`.
pub fn trashed_at(path: &str, id: Id, words: &str) -> String {
    let message: String = url::form_urlencoded::byte_serialize(words.as_bytes()).collect();
    let join = if path.contains('?') { '&' } else { '?' };
    format!("{path}{join}notice={message}&undo={id}")
}

fn refused(cx: &Cx, db: Id, message: &str) -> SeeOther {
    refused_at(&back_to(cx, db), message)
}

/// A refusal for a form `db_script` may send (it keeps the form open with the reason), else
/// back to the database page with the reason at the top.
fn refuse(cx: &Cx, db: Id, message: &str) -> Result<Response> {
    saved(cx, &back_to(cx, db), Err(message.to_owned()))
}

/// Whether the request comes from `db_script`, which saves without leaving the page.
fn wants_json(cx: &Cx) -> bool {
    headers(cx)
        .get(header::ACCEPT)
        .and_then(|accept| accept.to_str().ok())
        .is_some_and(|accept| accept.contains("application/json"))
}

/// The answer to a save: for `db_script`, `{}` or the refusal as JSON; for a plain form, a
/// redirect to `back`, with the refusal shown at the top.
pub fn saved(cx: &Cx, back: &str, outcome: std::result::Result<(), String>) -> Result<Response> {
    match (wants_json(cx), outcome) {
        (true, Ok(())) => Json(json!({})).into_response(cx),
        // A 200: the request worked, the value did not; browsers log every 4xx as an error.
        (true, Err(error)) => {
            Json(json!({ "error": crate::i18n::say(cx, &error) })).into_response(cx)
        }
        (false, Ok(())) => see_other(back).into_response(cx),
        (false, Err(error)) => refused_at(back, &error).into_response(cx),
    }
}

/// The `parent` field: a page id, or empty for the top level.
pub fn parent_of(fields: &[(String, String)]) -> Option<Id> {
    one(fields, "parent").parse().ok()
}

use oxidt_notes_core::property_form::{self, Change, name_of};

#[route(POST "/databases")]
pub async fn create_database(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let parent = parent_of(&fields);
    if let Err(error) = tree::check_parent(&store::tree(pool()).await?, parent) {
        return Ok(refused_at("/", &error.to_string()));
    }
    let id = store::create_database(pool(), "", parent).await?;
    Ok(see_other(format!("/db/{id}")))
}

/// The title or the icon, from the header at the top of the database.
#[route(POST "/db/{db_id}/title")]
pub async fn change_database(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let db = *db_id(cx)?;
    let here = back_to(cx, db);
    let has = |name: &str| fields.iter().any(|(key, _)| key == name);
    if has("title") {
        match tree::title(one(&fields, "title")) {
            Ok(title) => store::rename_database(pool(), db, &title).await?,
            Err(error) => return saved(cx, &here, Err(error.to_string())),
        }
    }
    if has("icon") {
        match tree::icon(one(&fields, "icon")) {
            Ok(icon) => store::set_database_icon(pool(), db, icon.as_deref()).await?,
            Err(error) => return saved(cx, &here, Err(error.to_string())),
        }
    }
    saved(cx, &here, Ok(()))
}

/// Moves the database into a page, or to the top level, as a page moves.
#[route(POST "/db/{db_id}/move")]
pub async fn move_database(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let db = *db_id(cx)?;
    let here = back_to(cx, db);
    let parent = parent_of(&fields);
    if let Err(error) = tree::check_move(&store::tree(pool()).await?, db, parent) {
        return Ok(refused_at(&here, &error.to_string()));
    }
    store::move_database(pool(), db, parent).await?;
    Ok(see_other(here))
}

#[route(POST "/db/{db_id}/delete")]
pub async fn delete_database(cx: &Cx) -> Result<SeeOther> {
    let db = *db_id(cx)?;
    let name = store::database(pool(), db).await?.ok_or_not_found()?.name;
    let rows = store::rows(pool(), db).await?.len();
    store::trash(pool(), db).await?;
    Ok(see_other(trashed_at(
        "/",
        db,
        &moved_words(&|text| t(cx, text), &name, 0, Some(rows)),
    )))
}

/// A relation's or reference's picker as you type: `{"items": [{"id", "title"}]}`, a first
/// page of the rows (or, for a page reference, the pages) whose title contains `q`.
#[route(GET "/db/{db_id}/properties/{property_id}/options")]
pub async fn property_options(cx: &Cx) -> Result<Response> {
    #[topcoat::router::query_params(error = bad_request)]
    struct Find {
        q: Option<String>,
    }
    let (db, id) = (*db_id(cx)?, *property_id(cx)?);
    let query = topcoat::router::query_params::<Find>(cx)?;
    let text = query.q.as_deref().unwrap_or("");
    let properties = store::properties(pool(), db).await?;
    let property = properties.iter().find(|p| p.id == id).ok_or_not_found()?;
    let choices = match &property.kind {
        PropertyKind::Relation(config) => {
            store::row_choices(pool(), config.database_id, text, crate::read::FIRST_CHOICES).await?
        }
        PropertyKind::Reference(config) if config.target == "page" => {
            crate::wiki::page_choices(pool(), text, crate::read::FIRST_CHOICES).await?
        }
        _ => None::<Vec<(Id, String)>>.ok_or_not_found()?,
    };
    let items: Vec<serde_json::Value> = choices
        .into_iter()
        .map(|(id, title)| json!({ "id": id, "title": title }))
        .collect();
    Json(json!({ "items": items })).into_response(cx)
}

#[route(POST "/db/{db_id}/properties")]
pub async fn add_property(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let db = *db_id(cx)?;
    match create_property(db, &fields, &|text| t(cx, text)).await? {
        Ok(_) => saved(cx, &back_to(cx, db), Ok(())),
        Err(message) => refuse(cx, db, &message),
    }
}

/// Adds a property to `db` from the add-property form's fields (see `db_add_property`):
/// its id, or why it was refused. The route and the agent tools both add through it; `tr`
/// names a new status's default options in the creator's language (the agent's: English).
pub async fn create_property(
    db: Id,
    fields: &[(String, String)],
    tr: &(dyn Fn(&str) -> String + Sync),
) -> Result<std::result::Result<Id, String>> {
    let all = store::all_properties(pool()).await?;
    let own = all.get(&db).cloned().unwrap_or_default();
    let references: Vec<&str> = crate::wiki::REFERENCES
        .iter()
        .map(|(target, _)| *target)
        .collect();
    let new = match property_form::new_property(
        fields,
        db,
        &own,
        |other| all.get(&other).cloned(),
        &references,
    ) {
        Ok(new) => new,
        Err(message) => return Ok(Err(message)),
    };
    let new = new.with_default_names(tr);
    let (name, kind) = (new.name.as_str(), new.kind);
    let id = store::add_property(pool(), db, name, &kind).await?;
    // "Also show on the other database": the synced property, then the pair's link.
    if let PropertyKind::Relation(config) = &kind
        && new.two_way
    {
        let database = store::database(pool(), db).await?.ok_or_not_found()?;
        let synced_name = relations::synced_name(&database.name, name, config.database_id == db);
        let synced = PropertyKind::Relation(RelationConfig::synced(db, id));
        let synced_id =
            store::add_property(pool(), config.database_id, &synced_name, &synced).await?;
        let paired = PropertyKind::Relation(RelationConfig {
            synced_property_id: Some(synced_id),
            ..config.one_way()
        });
        store::set_kind(pool(), id, &paired).await?;
    }
    Ok(Ok(id))
}

#[route(POST "/db/{db_id}/properties/{item_id}")]
pub async fn change_property(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let (db, id) = (*db_id(cx)?, *item_id(cx)?);
    let action = one(&fields, "action");
    // `db_script` saves each control of the editor in place and gets JSON. A plain form: a saved
    // setting closes the editor; a refusal comes back to it (`?edit=`) with the reason. Option
    // and type edits stay in the editor: there is usually more to change. The header menu's
    // rename (no action) stays on the table.
    let editor = edit_at(cx, db, id);
    let table = back_to(cx, db);
    let (done, refused) = match action {
        "option" | "type" | "rename" => (&editor, &editor),
        "" => (&table, &table),
        _ => (&table, &editor),
    };
    match apply_property(db, id, &fields).await? {
        Applied::Saved => saved(cx, done, Ok(())),
        Applied::Refused(message) => saved(cx, refused, Err(message)),
        Applied::Deleted => back(cx, db).into_response(cx),
        Applied::NotFound => Ok(None::<Response>.ok_or_not_found()?),
    }
}

/// What a property edit came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Applied {
    Saved,
    Deleted,
    /// Why, for people.
    Refused(String),
    NotFound,
}

impl From<Edited> for Applied {
    fn from(edited: Edited) -> Self {
        match edited {
            Edited::Saved => Self::Saved,
            Edited::Refused(message) => Self::Refused(message),
            Edited::NotFound => Self::NotFound,
        }
    }
}

/// Edits a property of `db` from the property editor's fields (see `db_property_edit`):
/// `action` with its fields, or a rename (`name`). The route and the agent tools both edit
/// through it.
pub async fn apply_property(db: Id, id: Id, fields: &[(String, String)]) -> Result<Applied> {
    let answer = |edited: Edited| -> Result<Applied> { Ok(edited.into()) };
    let (properties, unreadable) = store::properties_read(pool(), db).await?;
    let Some(property) = properties.iter().find(|property| property.id == id) else {
        // A property that cannot be read can only be deleted.
        if property_form::one(fields, "action") == "delete"
            && unreadable.iter().any(|property| property.id == id)
        {
            store::delete_property(pool(), db, id).await?;
            return Ok(Applied::Deleted);
        }
        return Ok(Applied::NotFound);
    };
    let all = store::all_properties(pool()).await?;
    let (rename, change) = match property_form::change(fields, db, property, &properties, |other| {
        all.get(&other).cloned()
    }) {
        Ok(read) => read,
        Err(message) => return answer(Edited::Refused(message)),
    };
    if let Some(name) = &rename {
        store::rename_property(pool(), db, id, name).await?;
    }
    match change {
        Change::Rename => Ok(Applied::Saved),
        Change::Delete => {
            // A relation goes in one transaction under its pair's lock; deleting either side
            // of a pair leaves the other as a one-way relation with the pair's links.
            store::delete_property(pool(), db, id).await?;
            // Every view forgets the property: its columns, sorts, rules, grouping and cards.
            let properties = store::properties(pool(), db).await?;
            // A view whose settings cannot be read keeps them until it is itself changed.
            let (views, unreadable) = store::views_read(pool(), db).await?;
            for mut view in views
                .into_iter()
                .filter(|view| !unreadable.contains_key(&view.id))
            {
                view.config.repair(view.view_type, &properties);
                store::save_view(pool(), db, view.id, &view.config).await?;
            }
            Ok(Applied::Deleted)
        }
        Change::Config(kind) => answer(edits::set_config(pool(), db, id, &kind).await?),
        Change::Relation { limit, two_way } => {
            answer(edits::set_relation(pool(), db, id, limit, two_way).await?)
        }
        Change::Option(change) => answer(edits::edit_options(pool(), db, id, change).await?.0),
        Change::Type(to) => answer(edits::change_type(pool(), db, id, to).await?),
    }
}

/// A formula's result type or its error while it is typed (`db_script`): `{"type": …}`,
/// `{"error": …}`, or `{}` for an empty one. `property` is the formula being edited, if any.
#[route(POST "/db/{db_id}/formula")]
pub async fn preview_formula(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let db = *db_id(cx)?;
    let properties = store::properties(pool(), db).await?;
    let property = one(&fields, "property").parse::<Id>().ok();
    let expression = fields
        .iter()
        .find(|(key, _)| key == "expression")
        .map_or("", |(_, value)| value.as_str());
    let (people, pages) = (HashMap::new(), BTreeMap::new());
    let scope = formula::FillScope {
        tz: "UTC",
        people: &people,
        pages: &pages,
    };
    let preview = formula::preview(&properties, property, expression, &mut [], &scope);
    let answer = match (preview.error, preview.result_type) {
        (Some(error), _) => json!({ "error": error.message }),
        (None, Some(result)) if !expression.trim().is_empty() => json!({ "type": result }),
        _ => json!({}),
    };
    Json(answer).into_response(cx)
}

/// The database page with `property`'s editor open, its `?view=` kept.
fn edit_at(cx: &Cx, db: Id, property: Id) -> String {
    let back = back_to(cx, db);
    let join = if back.contains('?') { '&' } else { '?' };
    format!("{back}{join}edit={property}")
}

/// A formula's refusal, for people: the message, and where it is when it is not the whole
/// expression.
/// A new row. Fields named like cells (`p_{property}`) set its first values, as "New" in a
/// board column does for the column's property; each is checked like a cell save.
#[route(POST "/db/{db_id}/rows")]
pub async fn add_row(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let db = *db_id(cx)?;
    let properties = store::properties(pool(), db).await?;
    let mut values = Vec::new();
    for property in properties
        .iter()
        .filter(|p| has_field(&p.kind) || matches!(p.kind, PropertyKind::Reference(_)))
    {
        let given = all(&fields, &field_name(property));
        if given.is_empty() {
            continue;
        }
        let raw = value_from_form_in(&property.kind, &given, &number_style(cx));
        match parse_value(&property.kind, &raw) {
            Ok(Some(value)) => values.push((property.id, value.to_json())),
            Ok(None) => {}
            Err(()) => {
                let message = format!("{}: {}", property.name, refusal(&property.kind, &raw));
                return refuse(cx, db, &message);
            }
        }
    }
    let row = store::add_row(pool(), db, "").await?;
    for (property, value) in &values {
        store::set_value(pool(), db, row, *property, Some(value), None).await?;
    }
    // `db_script` gets the new row's id and puts the cursor in its title; a plain form opens
    // the row, whose title field has focus.
    if wants_json(cx) {
        return Json(json!({ "row": row })).into_response(cx);
    }
    see_other(format!("{}&row={row}", view_url(cx, db))).into_response(cx)
}

/// A row's body, saved as you type, like a page's.
#[route(POST "/db/{db_id}/rows/{item_id}/body")]
pub async fn save_row_body(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let (db, id) = (*db_id(cx)?, *item_id(cx)?);
    // Not `one`: it trims, and the body keeps its whitespace.
    let raw = fields
        .iter()
        .find(|(key, _)| key == "body")
        .map_or("", |(_, value)| value.as_str());
    let here = format!("{}&row={id}", view_url(cx, db));
    match tree::body(raw) {
        Ok(body) => {
            let written =
                store::set_row_body(pool(), db, id, &body, base_of(&fields), base_text(&fields))
                    .await?;
            field_saved(cx, &here, written, |now| {
                oxidt_notes_core::conflict::of_text(
                    now.as_ref().and_then(|v| v.as_str()).unwrap_or_default(),
                )
            })
        }
        Err(error) => saved(cx, &here, Err(error.to_string())),
    }
}

/// One cell, edited in the grid. The title property's field is the row's title.
#[route(POST "/db/{db_id}/rows/{item_id}/cells/{property_id}")]
pub async fn set_cell(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let (db, row, id) = (*db_id(cx)?, *item_id(cx)?, *property_id(cx)?);
    let here = back_to(cx, db);
    let properties = store::properties(pool(), db).await?;
    let Some(property) = properties.iter().find(|property| property.id == id) else {
        return saved(cx, &here, Err("That property no longer exists.".to_owned()));
    };
    let values = all(&fields, &field_name(property));
    if property.kind == PropertyKind::Title {
        let title: String = values
            .first()
            .map_or("", |title| title.trim())
            .chars()
            .take(500)
            .collect();
        let written = store::set_row_title(pool(), db, row, &title, base_of(&fields)).await?;
        return field_saved(cx, &here, written, |now| {
            oxidt_notes_core::conflict::of_title(
                now.as_ref().and_then(|v| v.as_str()).unwrap_or_default(),
                &title,
            )
        });
    }
    if matches!(property.kind, PropertyKind::Relation(_)) {
        return match links::save_cell(pool(), db, row, property, &values).await? {
            Outcome::Saved => saved(cx, &here, Ok(())),
            Outcome::Refused(message) => saved(cx, &here, Err(message)),
            Outcome::NotFound | Outcome::Stale => Ok(None::<Response>.ok_or_not_found()?),
        };
    }
    if !has_field(&property.kind) && !matches!(property.kind, PropertyKind::Reference(_)) {
        let message = format!("\"{}\" is worked out, not typed.", property.name);
        return saved(cx, &here, Err(message));
    }
    let raw = value_from_form_in(&property.kind, &values, &number_style(cx));
    match parse_value(&property.kind, &raw) {
        Ok(value) => {
            let value = value.map(|value| value.to_json());
            let written =
                store::set_value(pool(), db, row, id, value.as_ref(), base_of(&fields)).await?;
            field_saved(cx, &here, written, |now| {
                oxidt_notes_core::conflict::of_value_in(
                    property,
                    now.as_ref(),
                    value.as_ref(),
                    &number_style(cx),
                    &time_zone(cx),
                )
            })
        }
        Err(()) => saved(cx, &here, Err(refusal(&property.kind, &raw))),
    }
}

/// The tag of the value the editor showed (`value_tag`), when it sent one.
fn base_of(fields: &[(String, String)]) -> Option<&str> {
    Some(one(fields, "base")).filter(|base| !base.is_empty())
}

/// The text a body's editor started from (`base_text`), sent by `db_script` so a stale save
/// can be merged; untrimmed, and present even when empty (an empty body is a base too).
pub fn base_text(fields: &[(String, String)]) -> Option<&str> {
    fields
        .iter()
        .find(|(key, _)| key == "base_text")
        .map(|(_, value)| value.as_str())
}

/// A guarded field's save answered (cells, the row's title and body, a page's title and
/// body). For `db_script`: `{"base": …}` with the tag of what is stored now, so its next save
/// does not go stale against itself; when someone else changed it meanwhile, nothing was
/// written and the answer is `{"conflict": true, "error": "Changed to 31 h while you were
/// editing.", "keep": "Keep 31 h", "replace": "Use 50 h", "base": …}` (and `theirs`, a body in
/// full), worded by `oxidt_notes_core::conflict` from what is stored now; a save naming `base`
/// replaces it on purpose. A body merged with someone else's changes is answered
/// `{"base": …, "merged": "<the body now>"}`.
pub fn field_saved(
    cx: &Cx,
    back: &str,
    written: store::CellWrite,
    conflict: impl FnOnce(Option<serde_json::Value>) -> oxidt_notes_core::conflict::Conflict,
) -> Result<Response> {
    match written {
        store::CellWrite::Missing => Ok(None::<Response>.ok_or_not_found()?),
        store::CellWrite::Saved { base } if wants_json(cx) => {
            Json(json!({ "base": base })).into_response(cx)
        }
        store::CellWrite::Merged { base, text } if wants_json(cx) => {
            Json(json!({ "base": base, "merged": text })).into_response(cx)
        }
        store::CellWrite::Saved { .. } | store::CellWrite::Merged { .. } => {
            see_other(back).into_response(cx)
        }
        store::CellWrite::Changed { base, current } => {
            let said = conflict(current);
            let say = |text: &str| crate::i18n::say(cx, text);
            let message = say(&said.message);
            if wants_json(cx) {
                Json(json!({
                    "conflict": true,
                    "error": message,
                    "keep": say(&said.keep),
                    "replace": say(&said.replace),
                    "theirs": said.theirs,
                    "base": base,
                }))
                .into_response(cx)
            } else {
                // Without script, the page shows what is stored now; saving again replaces it.
                noticed_at(
                    back,
                    &format!(
                        "{message} {}",
                        t(cx, "Nothing was saved; save again to use yours.")
                    ),
                )
                .into_response(cx)
            }
        }
    }
}

/// A 404 when a write found nothing to write: a row or property id from another database.
fn found(written: bool) -> Result<()> {
    written.then_some(()).ok_or_not_found()?;
    Ok(())
}

#[route(POST "/db/{db_id}/rows/{item_id}")]
pub async fn change_row(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let (db, id) = (*db_id(cx)?, *item_id(cx)?);
    // A refusal comes back to the row's form (`db_script` keeps what was typed); a save goes
    // back to the view.
    let form = format!("{}&row={id}", view_url(cx, db));
    let table = back_to(cx, db);
    if one(&fields, "action") == "delete" {
        let title = store::row_text(pool(), id)
            .await?
            .map(|row| row.title)
            .unwrap_or_default();
        found(store::trash_row(pool(), db, id).await?)?;
        let back = trashed_at(
            &table,
            id,
            &moved_words(&|text| t(cx, text), &title, 0, None),
        );
        return if wants_json(cx) {
            Json(json!({ "done": back })).into_response(cx)
        } else {
            see_other(back).into_response(cx)
        };
    }
    let properties = store::properties(pool(), db).await?;
    // Every field and relation in one transaction: a refusal changes nothing.
    // The revision the form was read at: a row changed meanwhile is not overwritten.
    let expected = one(&fields, "revision").parse::<i64>().ok();
    match links::save_row_form(
        pool(),
        db,
        id,
        &properties,
        &fields,
        expected,
        &number_style(cx),
    )
    .await?
    {
        Outcome::Saved => saved(cx, &table, Ok(())),
        Outcome::Refused(message) => saved(cx, &form, Err(message)),
        Outcome::Stale => {
            // What was typed comes back in the form, with the fields that changed named.
            let mut rows = store::rows(pool(), db).await?;
            store::fill_relations(pool(), &properties, &mut rows).await?;
            let current = rows
                .into_iter()
                .find(|row| row.id == id)
                .ok_or_not_found()?;
            let changed: Vec<&str> = properties
                .iter()
                .filter(|property| {
                    let posted = one(&fields, &format!("base_{}", field_name(property)));
                    let now = if property.kind == PropertyKind::Title {
                        value_tag(Some(&json!(current.title)))
                    } else {
                        value_tag(current.values.get(&property.id.to_string()))
                    };
                    !posted.is_empty() && posted != now
                })
                .map(|property| property.name.as_str())
                .collect();
            let draft: String = url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(fields.iter().filter(|(key, _)| {
                    key == "title" || key.starts_with("p_") || key.starts_with("base_")
                }))
                .finish();
            let message = if changed.is_empty() {
                STALE_ROW.to_owned()
            } else {
                format!("{STALE_ROW} Changed meanwhile: {}.", changed.join(", "))
            };
            let back = format!(
                "{form}&draft={}",
                url::form_urlencoded::byte_serialize(draft.as_bytes()).collect::<String>()
            );
            noticed_at(&back, &message).into_response(cx)
        }
        Outcome::NotFound => Ok(None::<Response>.ok_or_not_found()?),
    }
}

/// The database page with a view selected, so a row's form can add `&row=`.
fn view_url(cx: &Cx, db: Id) -> String {
    let back = back_to(cx, db);
    if back.contains('?') {
        back
    } else {
        format!("{back}?")
    }
}

/// The view a route names, or a 404.
async fn load_view(db: Id, id: Id) -> Result<DatabaseView> {
    let views = store::views(pool(), db).await?;
    Ok(views
        .into_iter()
        .find(|view| view.id == id)
        .ok_or_not_found()?)
}

/// Validates the changed view against the properties and stores it.
async fn save_view(cx: &Cx, db: Id, view: &mut DatabaseView) -> Result<SeeOther> {
    let properties = store::properties(pool(), db).await?;
    let here = at_view(cx, db, Some(view.id));
    if let Err(field) = view.config.validate(view.view_type, &properties) {
        return Ok(refused_at(&here, &format!("The view is invalid: {field}.")));
    }
    store::save_view(pool(), db, view.id, &view.config).await?;
    Ok(see_other(here))
}

/// A new view of the chosen type, named after it, with the default config for that type.
#[route(POST "/db/{db_id}/views")]
pub async fn add_view(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let db = *db_id(cx)?;
    let built = [
        ViewType::Table,
        ViewType::Board,
        ViewType::List,
        ViewType::Chart,
    ];
    let Some(view_type) = ViewType::parse(one(&fields, "type")).filter(|t| built.contains(t))
    else {
        return Ok(refused(cx, db, "That kind of view is not here yet."));
    };
    if store::views(pool(), db).await?.len() >= MAX_VIEWS {
        return Ok(refused(
            cx,
            db,
            &format!("A database has room for {MAX_VIEWS} views."),
        ));
    }
    let properties = store::properties(pool(), db).await?;
    let mut config = ViewConfig::for_view(view_type, &properties);
    if view_type == ViewType::Chart && !one(&fields, "source").is_empty() {
        let (Ok(source), Ok(metric)) = (
            one(&fields, "source").parse(),
            one(&fields, "metric").parse(),
        ) else {
            return Ok(refused(cx, db, "Invalid chart settings."));
        };
        let mut original = load_view(db, source).await?;
        original.config.repair(original.view_type, &properties);
        let shown = oxidt_notes_core::view_properties(&properties, &original);
        for column in &mut config.columns {
            column.hidden = !shown.iter().any(|p| p.id == column.property_id);
        }
        config.filter = original.config.filter;
        config.sorts = original.config.sorts;
        config.chart = Some(ChartConfig {
            metric: Some(metric),
            ..ChartConfig::default()
        });
        if config.validate(view_type, &properties).is_err() {
            return Ok(refused(cx, db, "Invalid chart settings."));
        }
    }
    // Stored without a name: each reader sees its type in their language until someone names it.
    let name = "";
    let id = store::add_view(pool(), db, name, view_type, &config).await?;
    Ok(see_other(at_view(cx, db, Some(id))))
}

/// The view's menu: rename, duplicate, delete, and its properties and grouping.
#[route(POST "/db/{db_id}/views/{view_id}")]
pub async fn change_view(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let db = *db_id(cx)?;
    let mut view = load_view(db, *view_id(cx)?).await?;
    let here = at_view(cx, db, Some(view.id));
    let properties = store::properties(pool(), db).await?;
    // The group a board column stands for: an option id, or empty for "No …".
    let group = || Some(one(&fields, "group").to_owned()).filter(|group| !group.is_empty());
    match one(&fields, "action") {
        "rename" => {
            let Some(name) = name_of(one(&fields, "name")) else {
                return Ok(refused_at(&here, "A view needs a name."));
            };
            store::rename_view(pool(), db, view.id, name).await?;
            Ok(see_other(here))
        }
        "duplicate" => {
            if store::views(pool(), db).await?.len() >= MAX_VIEWS {
                return Ok(refused_at(
                    &here,
                    &format!("A database has room for {MAX_VIEWS} views."),
                ));
            }
            // A copy needs a name of its own, so it gets one in its maker's language.
            let base = if view.name.trim().is_empty() {
                t(cx, view.view_type.label())
            } else {
                view.name.clone()
            };
            let name = oxidt_notes_core::model::copy_name(&base, &|key| t(cx, key));
            let id = store::add_view(pool(), db, &name, view.view_type, &view.config).await?;
            Ok(see_other(at_view(cx, db, Some(id))))
        }
        "delete" => {
            if store::delete_view(pool(), db, view.id).await? {
                Ok(see_other(format!("/db/{db}")))
            } else {
                Ok(refused_at(&here, "A database keeps at least one view."))
            }
        }
        "chart" if view.view_type == ViewType::Chart => {
            let optional = |name| Some(one(&fields, name)).filter(|value| !value.is_empty());
            let Ok(chart) = serde_json::from_value::<ChartConfig>(json!({
                "kind": one(&fields, "kind"),
                "metric": optional("metric"),
                "group_by": optional("group_by"),
                "aggregate": one(&fields, "aggregate"),
            })) else {
                return Ok(refused_at(&here, "Invalid chart settings."));
            };
            view.config.chart = Some(chart);
            save_view(cx, db, &mut view).await
        }
        "properties" => {
            let shown = all(&fields, "shown");
            for property in &properties {
                let on = shown.contains(&property.id.to_string().as_str());
                view.config
                    .set_shown(view.view_type, &properties, property, on);
            }
            save_view(cx, db, &mut view).await
        }
        "group_by" => {
            view.config.group_by = one(&fields, "property").parse().ok();
            save_view(cx, db, &mut view).await
        }
        "hide" => {
            if let Some(property) = one(&fields, "property")
                .parse::<Id>()
                .ok()
                .and_then(|id| properties.iter().find(|p| p.id == id))
            {
                view.config
                    .set_shown(view.view_type, &properties, property, false);
            }
            save_view(cx, db, &mut view).await
        }
        "hide_empty" => {
            view.config.hide_empty_groups = one(&fields, "on") == "on";
            save_view(cx, db, &mut view).await
        }
        "hide_group" => {
            let group = group();
            if !view.config.hidden_groups.contains(&group) {
                view.config.hidden_groups.push(group);
            }
            save_view(cx, db, &mut view).await
        }
        "show_group" => {
            let group = group();
            view.config.hidden_groups.retain(|hidden| *hidden != group);
            save_view(cx, db, &mut view).await
        }
        _ => Ok(refused_at(&here, "Unknown action.")),
    }
}

/// The view's sorts: `action` is `add` (`property`, `direction`; a property sorted by
/// already keeps its place and takes the direction), `up` or `down` (`index`), `remove`
/// (`index`) or `clear`. Without `action` the sort is replaced by `property` alone, or
/// cleared when it is empty.
#[route(POST "/db/{db_id}/views/{view_id}/sort")]
pub async fn set_sort(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let db = *db_id(cx)?;
    let mut view = load_view(db, *view_id(cx)?).await?;
    let here = at_view(cx, db, Some(view.id));
    let direction = if one(&fields, "direction") == "desc" {
        SortDirection::Desc
    } else {
        SortDirection::Asc
    };
    let property = one(&fields, "property").parse::<Id>().ok();
    let index = one(&fields, "index").parse::<usize>().ok();
    match (one(&fields, "action"), property, index) {
        ("add", Some(property), _) => {
            if !view.config.add_sort(property, direction) {
                return Ok(refused_at(
                    &here,
                    &format!("A view sorts by at most {MAX_SORTS} properties."),
                ));
            }
        }
        ("up" | "down", _, Some(index)) => {
            view.config.move_sort(index, one(&fields, "action") == "up")
        }
        ("remove", _, Some(index)) => view.config.remove_sort(index),
        ("clear", _, _) | ("", None, _) => view.config.sorts.clear(),
        ("", Some(property), _) => {
            view.config.sorts.clear();
            view.config.add_sort(property, direction);
        }
        _ => return Ok(refused_at(&here, "Pick a property to sort by.")),
    }
    save_view(cx, db, &mut view).await
}

/// One column's width in this view (`property`, `width` in pixels), from `db_script` when a
/// header's edge was dragged.
#[route(POST "/db/{db_id}/views/{view_id}/width")]
pub async fn set_width(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let (db, view) = (*db_id(cx)?, *view_id(cx)?);
    let property: Id = one(&fields, "property").parse().ok().ok_or_not_found()?;
    let width: u64 = one(&fields, "width").parse().ok().ok_or_not_found()?;
    found(store::set_column_width(pool(), db, view, property, width).await?)?;
    saved(cx, &at_view(cx, db, Some(view)), Ok(()))
}

#[route(POST "/db/{db_id}/views/{view_id}/filter")]
pub async fn add_filter(cx: &Cx, Form(fields): Fields) -> Result<Response> {
    let db = *db_id(cx)?;
    let mut view = load_view(db, *view_id(cx)?).await?;
    let here = at_view(cx, db, Some(view.id));
    let properties = store::properties(pool(), db).await?;
    let property = one(&fields, "property")
        .parse::<Id>()
        .ok()
        .and_then(|id| properties.iter().find(|property| property.id == id));
    let operator: Option<FilterOperator> =
        serde_json::from_value(json!(one(&fields, "operator"))).ok();
    let (Some(property), Some(operator)) = (property, operator) else {
        return saved(
            cx,
            &here,
            Err("Pick a property and a condition.".to_owned()),
        );
    };
    let Some(kind) = filter_value_kind(property.kind.filter_type(), operator) else {
        return saved(
            cx,
            &here,
            Err("That condition does not fit the property.".to_owned()),
        );
    };
    // A number is typed in the property's format: "more than 20" on a percent is 20%.
    let all = store::all_properties(pool()).await?;
    let formats = rollups::number_formats(&properties, |other| {
        all.get(&other).cloned().unwrap_or_default()
    });
    let number = number_config(property, &formats);
    let value = match filter_value_in(kind, one(&fields, "value"), number, &number_style(cx)) {
        Ok(value) => value,
        Err(message) => return saved(cx, &here, Err(message.to_owned())),
    };
    // A rule changed from its chip replaces the one at `index`; otherwise it is added.
    let rule = FilterNode::Rule(FilterRule {
        property_id: property.id,
        operator,
        value,
    });
    match one(&fields, "index").parse::<usize>() {
        Ok(index) if index < view.config.filter.children.len() => {
            view.config.filter.children[index] = rule;
        }
        _ => view.config.filter.children.push(rule),
    }
    // Answered as JSON to `db_script`, which keeps the filter form open on a refusal.
    let properties = store::properties(pool(), db).await?;
    if let Err(field) = view.config.validate(view.view_type, &properties) {
        return saved(cx, &here, Err(format!("The view is invalid: {field}.")));
    }
    store::save_view(pool(), db, view.id, &view.config).await?;
    saved(cx, &here, Ok(()))
}

/// Removes every filter rule of the view: "Clear the filter" when nothing matches.
#[route(POST "/db/{db_id}/views/{view_id}/filter/clear")]
pub async fn clear_filter(cx: &Cx) -> Result<SeeOther> {
    let db = *db_id(cx)?;
    let mut view = load_view(db, *view_id(cx)?).await?;
    view.config.filter.children.clear();
    save_view(cx, db, &mut view).await
}

#[route(POST "/db/{db_id}/views/{view_id}/filter/remove")]
pub async fn remove_filter(cx: &Cx, Form(fields): Fields) -> Result<SeeOther> {
    let db = *db_id(cx)?;
    let mut view = load_view(db, *view_id(cx)?).await?;
    if let Ok(index) = one(&fields, "index").parse::<usize>()
        && index < view.config.filter.children.len()
    {
        view.config.filter.children.remove(index);
    }
    save_view(cx, db, &mut view).await
}
