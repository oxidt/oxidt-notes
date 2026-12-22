# oxidt-notes

Notion-like databases for Rust apps: typed properties, cell values, saved views
with filters and sorts, rollups and a formula language.

- `crates/core` (`oxidt-notes-core`): the rules, with no storage and no
  rendering. It works in any Rust app, server-rendered (Topcoat) or Dioxus.
- `crates/postgres` (`oxidt-notes-postgres`): optional Postgres storage for pages,
  databases, rows, version history and trash ([README](crates/postgres/README.md)).
- `src/components` (`oxidt-notes`): a Topcoat UI registry that renders the
  core types with [oxidt-ui](https://github.com/oxidt/oxidt-ui)'s theme classes.
- `gallery/`: a page that shows the components with sample data.
- [`examples/quickstart/`](examples/quickstart/src/main.rs) builds a standalone GenUI report.
- `examples/demo/`: a small Notion-like app with Postgres storage: a sidebar
  tree of pages and databases, Markdown pages, and databases edited in a grid.

The app owns storage. It keeps properties, row values (one JSON value per
property id) and view configs in its own tables, and calls the crate to
validate and compute.

## GenUI quickstart

Build the example with [GenUI v0.6.1](https://github.com/oxidt/genui/tree/v0.6.1) from GitHub.

```sh
just quickstart
```

Open the printed file URL. The HTML includes the report, styles and interactions.
It works offline without Postgres, a server or a JavaScript build.

- Select Thursday in the line chart to pin its 14 hours above the chart.
- Select Engineering in the bar chart to see its 17 hours.
- Filter the work log by `Engineering` and sort by **Hours** to see the two tasks
  behind that total. Filtering only affects the table.

In [`main.rs`](examples/quickstart/src/main.rs), edit `sample()` and rerun the
command. `data()` uses `ChartConfig::points` to group the rows and
`cell_display` for the table. GenUI binds the four views to those results.
The generated file contains all sample rows, including any you filter out.

To try unreleased GenUI changes from a sibling checkout, add the following
to the git-ignored `examples/quickstart/.cargo/config.toml` and rerun
`just quickstart`. The checkout must match the pinned GenUI version.

```toml
[patch."https://github.com/oxidt/genui"]
oxidt-genui = { path = "../../../oxidt-genui" }
```

### Ask the work log

`just ask` runs the [local prompt demo](examples/quickstart/src/ask.rs) at
[127.0.0.1:3102](http://127.0.0.1:3102). It needs llama.cpp with
`llama-completion`. Cache the public Qwen model once (about 1.1 GB).

```sh
llama-completion -hf Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF:Q4_K_M -p "Hello" -n 1
just ask
```

Try “Compare the teams in a table” or “Show total hours and a line chart for
the week”. Expand **Show generated layout** to inspect the model's output.
Each request runs locally with `--offline`. The model sees the question and
seven allowed views. It chooses up to four and arranges them in a row or stack.
GenUI binds those choices to the same ten sample tasks as the quickstart.
The model can choose the wrong view, but it cannot write the figures or HTML.

The first report is also saved to `examples/quickstart/target/ask.html`.
The snapshot works offline. Stop the live demo with Ctrl+C.

## What the core crate does

| Need | Use |
|---|---|
| Read a stored property; why one cannot be read | `Property::from_stored` (`DatabaseError::Corrupt` carries the reason), `UnreadableProperty` |
| Validate a new or changed property config | `PropertyKind::parse` |
| Validate a cell value before storing it | `parse_value` |
| Convert values on a type change | `convert` |
| Validate or repair a view against the properties | `ViewConfig::validate`, `ViewConfig::repair` |
| Filter and sort rows | `query_rows` |
| Search the displayed values of visible properties | `search_rows`, `RowSearch` with `view_properties` |
| Read a page of matching rows in the same order | `query_page`, `PageRequest` (`search` for the matches of a search), `RowPage` |
| Fill rollup and formula cells after a read | `compute` |
| Check a formula while the user types | `formula::preview`, `formula::checked` |
| What a cell shows (names, colours, number formats); a stored value that does not fit | `cell_display`, `cell_display_in` a reader's time zone (`CellDisplay::Invalid`), `raw_text`, `CellDisplay::words` |
| What an editor says when its value changed underneath, and the two choices ("Keep 31 h", "Untick it", "Leave it empty") | `conflict::of_value`, `of_title`, `of_text` |
| Two people's edits of one body merged, when they touch different lines | `merge::merge` (`Merged::Clean`, `Merged::Conflict`) |
| A cell as plain text | `ExportRow::new` + `cell_text` |
| A cell value from form fields | `value_from_form` |
| A new property's config from form fields | `property_config` |
| The filter conditions that fit a property | `filter_operators` |
| A filter rule's value from a form field | `filter_value` |
| Why a cell value was refused, in words that say what to enter | `refusal` |
| The config of a new view of a type | `ViewConfig::for_view` |
| Show or hide a property in a view (table column, card property) | `ViewConfig::set_shown` |
| A board's columns, "No …" column, order and hidden columns | `board::columns` |
| The cell values after a card moves to another column | `board::moved` |
| Which properties a board can group by | `board::groupable` |
| Every group a card can move to, hidden and empty ones included | `board::columns` → `Board::targets` |
| Add, reorder and remove a view's sorts | `ViewConfig::add_sort`, `move_sort`, `remove_sort` |
| Why a formula or rollup no longer works (a property it reads was deleted) | `formula::preview` (its error), `relations::lost` |
| A relation cell's link ids from form fields | `value_from_form` + `parse_value` (or `relations::parse_ids`) |
| The synced side of a two-way relation, and its name | `RelationConfig::synced`, `relations::synced_name` |
| A relation whose pair is gone | `RelationConfig::one_way` |
| A reference to things the app owns (issues, pages): its config, ids, what an unresolved target reads as, its label (`ENG-12 Fix login`) | `ReferenceConfig`, `references::parse_ids`, `references::titles`, `references::label` |
| The rollup functions that fit a target property | `rollups::fitting` |
| A rollup from its form's relation, property and function fields | `rollups::from_parts` |
| Check a new rollup | `rollups::check` |
| How a rollup's number shows (a sum of hours in `h`) | `rollups::number_formats`, `number_config` |
| A number as typed (`20,5`, `20%`, `12 kg`) and its edit text (a percent as 20) | `numbers::parse_text`, `numbers::edit_text` |
| A number in a reader's marks (`1.234,50 €`), and read as they type it (`1.234` is 1234 in German) | `numbers::NumberStyle`, `numbers::localize`, `numbers::parse_text_in` |
| A number in its format (`€1,234.50`, `16 h`, `20%`) | `format_number` |
| A number's format, currency, unit and decimals from edit fields | `edit::number_config` |
| Rename, recolour, add, move, regroup or delete an option | `edit::edit_options`, `edit::without_option` |
| Value and option counts for a confirmation | `edit::Usage` |
| The types a property can change to, and a dry run's counts | `edit::type_changes`, `convert` + `Conversion::counts` |
| A relation's limit, changed | `edit::limit_change` |
| What reads a property (rollups, its pair, formulas, board groupings) | `edit::dependents` |
| A stored formula with names instead of ids, for an edit field | `formula::readable` |
| Page titles, icons and bodies | `tree::title`, `tree::icon`, `tree::body` |
| Where a page or database may go in the tree | `tree::check_parent`, `tree::check_move` |
| Walk the tree | `tree::children`, `tree::ancestors`, `tree::descendants`, `tree::depth` |
| `[[links]]` in a body (outside code, links, images and HTML), what one resolves to, a body shown with its links as links, completion | `page_links::scan`, `resolve`, `shown`, `targets`, `suggestions` |
| Whether a save folds into the latest version (one actor, 5 minutes) | `history::folds` |
| What a row's version holds, and what restoring it writes or leaves alone | `history::row_snapshot`, `history::restore_plan` |

`tree` treats a database as a page with rows, as Notion does: pages and
databases share one tree, only a page holds children, nesting stops at
`tree::MAX_DEPTH` levels, and a page cannot move into its own subtree.

Property types: title, text, number, select, multi-select, status, date,
person, checkbox, URL, email, phone, files, unique ID, relation, rollup,
formula, button, and created/edited time and person.

View types include table, board, list, chart, calendar, gallery, timeline and form.
For charts, pass filtered and sorted rows to `chart::ChartConfig::points`.
The core returns labels and numbers and has no renderer dependency.

### Stored data the crate did not write

A stored value that does not fit its property (text in a number, an option that
was deleted, a checkbox holding `"yes"`) is never dropped or rewritten on a
read. Every reader counts it as **empty**: filters (`is empty` matches it),
sorts (it sorts with the empty values), board grouping (the "No …" column, or
a status's first "to do" option), rollups, formulas and export text.
`cell_display` alone tells it apart, as `CellDisplay::Invalid` with the raw
text capped at `RAW_CHARS`, so a view can mark it and a form can show it.

A stored property whose type or settings cannot be read fails
`Property::from_stored` with the reason. An app lists it apart as an
`UnreadableProperty`; to everything else it is missing, so views, filters,
sorts, formulas and rollups that use it degrade as for a deleted property.

## Topcoat components

```toml
[dependencies]
oxidt-icons = { version = "0.1", features = ["topcoat"] }
topcoat = { version = "=0.12.1", features = ["ui", "tailwind", "icon"] }
oxidt-notes-core = { git = "https://github.com/oxidt/oxidt-notes", tag = "v0.3.0" }
oxidt-notes = { git = "https://github.com/oxidt/oxidt-notes", tag = "v0.3.0" }
oxidt-ui = { git = "https://github.com/oxidt/oxidt-ui", tag = "v0.3.1" }
serde_json = "1"
```

```sh
topcoat ui init # once per app
topcoat ui add db_toolbar db_grid db_board db_list db_script --registry oxidt-notes
```

| Component | Shows |
|---|---|
| `db_cell` | One cell, read-only, from a `CellDisplay` |
| `db_table` | A view's visible columns and the rows passed in, read-only |
| `db_field` | The form input of one property, for a row form or a cell editor; a relation is a list of the target's rows to tick |
| `db_grid` | A Notion-style editable table (its cell editor, `grid_cell`, also shows a row opened as a page with `page: true`: each property's value as its cell shows it, a quiet "Empty", edited in place; the demo puts the empty ones past the first five behind "N more properties" when there are more than eight): type icons in the headers; a header menu (rename as you type, sort, filter by it, edit the property in place, hide in this view, delete with a confirmation naming the rows and what reads it); a "+" header to add a property; cell editors that open over the cell, as wide as their content; relation cells as chips with a picker; a row "Open" link on hover; a "New row" line; the first column stays pinned when the table scrolls sideways (at most 40 % of the width on phones); with the script, the right edge of a header resizes its column, dragged or with Left and Right, the arrow keys move between cells, and the header row stays in sight while the page scrolls |
| `db_add_property` | The "+" add-property menu: name, the types with icons, and the inputs the chosen type needs (a relation's database, "link one row at most" and "also show on the other database"; a rollup's relation, property and function, each narrowing the next (`rollup_fields`); a formula's live result type or error); a find-a-type box for a script to switch on |
| `db_toolbar` | The bar above a view: the view tabs (`db_views`), optional row search, Filter and Sort for the current view (Sort adds, reorders and removes several sorts), a "…" menu for the app's own actions, "New", and the active rules as chips that reopen their rule filled in, or remove it (only when there are any); on phones the tabs get a row of their own that scrolls sideways, with actions below and icon-only Filter and Sort buttons on the narrowest screens |
| `db_views` | The view tabs: one per view with its type icon, the current one's "…" menu (rename, Properties, Group by, Duplicate, Delete), and "+" with the add-view grid (types not built yet show "Soon") |
| `db_properties` | The Properties picker: which properties a view shows (table columns, card properties); each property's "…" (on hover or focus) links to its editor and deletes it after a confirmation that names what goes |
| `db_property_edit` | A property's editor, for a column menu pane or a dialog: its name; only its type's settings (a number's format, currency, unit and decimals; options renamed, recoloured, added, moved, regrouped or deleted with the rows they clear counted; a date's formats; a formula, refused with its message when it does not check; a relation's limit and other side; a rollup's calculation); "Change type" to review a dry run; "Delete property" with what it touches |
| `db_board` | A board: a column per option of the group property plus "No …", cards with chosen properties, "New" per column, a "Move to" menu per card, hidden columns listed at the end; "Move to" offers every group, hidden and empty ones too; a filter that matches nothing offers to clear it |
| `db_list` | A list: one line per row, title then the chosen properties at the right (on phones on a second line), "New row" |
| `db_types` | The addable types, their names and their Oxidt icons (`type_icon`) |
| `db_script` | The in-place editing: one inline script for every component above (see "The script and the routes") |
| `page_tree` | The sidebar tree of pages and databases; each item's "+" (add inside) and "…" (delete, or "Move to trash" with `trash: true`) show on hover or focus |
| `page_header` | A page's or database's icon and title, typed in place; "Add icon" shows on hover or focus; with `base`, a title changed underneath is not overwritten unseen |
| `db_row` | A row as a page: its title, its properties as their cells show them (each opening its cell's editor in place), "N more properties" when many are empty, the app's body as the `child`, and a "…" with the version history and "Move to trash" when the app passes them; the way back says `back_label` (such as the database's name) or "Back"; without script one form with "Save row" |
| `version_history` | A page's or row's versions as a dialog: the list (who, when, kind), the picked one read-only with a row's values, and "Restore this version" behind a confirmation that says what it replaces; the text is the app's `child` |
| `trash_list` | The trash's batch roots with Restore, and "Delete forever" behind a confirmation in each "…" |
| `notice` | A notice at the top of a screen ("Moved “Plan” to the trash."), with Undo when the app gives its address |

Below 40rem, toolbar and column menus open as bottom sheets with a close
button. With `db_script`, drag the handle down to dismiss a sheet. Filter and
Properties offer search when there are more than five choices. Enter opens
the first matching rule or toggles the first matching property.

Every change is a form POST, and menus and cell editors are native popovers
(the Popover API) and `<details>`, so none of them needs script. Each
component's doc comment lists the routes its forms post to; the app validates
with the core crate and redirects back. Secondary actions sit behind "…" menus
or show on hover and focus, and are always shown on touch screens. A read is:
load properties and rows, `compute`, `query_rows` with the view's filter and
sorts, then `db_grid` (or `db_table` for read-only).

Pass `search: Some(search)` to `db_toolbar` to enable row search. Read `search`
from the URL (default `""`). After `query_rows` and before paging or grouping,
narrow the rows in place with the same translations as the cells. To read
the matches in pages, pass the same `RowSearch` as `PageRequest::search` instead.

```rust,ignore
search_rows(&mut rows, RowSearch {
    text: search,
    columns: &view_properties(&properties, &view),
    people: &people,
    related_pages: &related_pages,
    number_formats: &number_formats,
    time_zone: &ctx.time_zone,
    tr: &|key| t(cx, key),
});
```

Search matches a case-insensitive substring in any single visible cell. It
uses option names, linked titles, localized numbers and dates, and `true`
or `false` for checkboxes. Blank searches keep all rows. The query stays
in the URL, separate from saved filters and sorts. Without script the form
submits a GET to `{base}?view=…&search=…`. With `db_script` the view updates
as you type. The demo's `data-clear-search` link clears only the search.

### Translation

Every text a component shows goes through one installed function,
`notes_text::t(cx, english) -> String`. As installed it returns the English, so an app
that does not translate gets exactly what it got before. To translate, edit
`components/notes_text.rs` once to call your own translator, keyed by the English text;
in Cadence:

```rust
pub fn t(cx: &Cx, english: &str) -> String {
    crate::i18n::Tr::new(cx).t(english)
}
```

- **Keep the edit.** `topcoat ui add` does not replace a file you changed; `topcoat ui add
  … --overwrite` does, and puts the identity version back. Re-apply the edit after it.
- **Templates.** A text with values is translated first, then filled:
  `t(cx, "Delete {name}?").replace("{name}", &name)`. A catalog keeps the placeholders
  as they are. Singular and plural are separate texts (`"1 more property"`,
  `"{n} more properties"`).
- **Label tables.** Type, view, rollup, colour and group names are English keys in tables
  (`db_types`, `db_views`); components translate them where they show them.
- **The script.** `db_script` renders its texts translated in a `data-labels` attribute
  (`db_script::LABELS`, keyed by the English); the script looks each one up and falls
  back to the English. It finds elements by data attributes, never by a label.
- **Agents stay English.** Helpers that both people and agents read take a translator
  (`EditContext::delete_question(&|text| t(cx, text), …)`); the agent tools pass
  `&str::to_owned`.
- **Core's texts.** Refusals, conflict and restore notes, filter and sort chips and reasons are
  English sentences made from `oxidt_notes_core::text::templates()`; `notes_text::t_core`
  matches one back to its template, translates that and puts the values back. Dates go
  through `t_date` (month names are catalog keys).
- **Numbers.** Core writes numbers in English (`€1,234.50`, `20%`, `0.5`). `notes_text::t_number`
  shows them in the reader's marks with `numbers::localize`, and `notes_text::number_style`
  is the style a person's forms are read in (`value_from_form_in`, `filter_value_in`,
  `form::row_form`, `conflict::of_value_in`). The style comes from three catalog keys
  (`NumberStyle::KEYS`): German translates `1,234.5` as `1.234,5`, `{symbol}{amount}` as
  `{amount} {symbol}` and `{number}%` as `{number} %`, so cells show `1.234,50 €` and `20 %`,
  and `1.234` typed is 1234 (a lone dot before exactly three digits groups thousands where
  the dot is the group mark). An app with its own number formatter replaces `t_number` and
  `number_style`. English reading is unchanged, so agents and imports read as before.
- **Time zone.** Cells show times, and "Today", in the zone `notes_text::time_zone` returns: UTC
  as installed. Return your reader's zone there and give `QueryContext::time_zone` the same one,
  or a cell can show another day than the one it filters by. `conflict::of_value_in` takes it
  too. A time is still edited as stored (`2026-11-20T14:00:00Z`), and agents and exports keep
  that form. If you installed the components before `time_zone` existed and edited
  `notes_text.rs`, copy the function into it.
- **Copies.** A duplicated view, property or database is named with `model::copy_name` and the
  maker's translator (`{name} (copy)`, German `{name} (Kopie)`); an agent's stay English.

A lint (`cargo test`, beside the boxing lint) fails when a component shows a text that
bypasses `t`: text nodes and `aria-label`, `title`, `placeholder` and `alt` values in
views, and any capitalised or multi-word literal elsewhere. It cannot tell a single
lowercase word shown to people from an identifier, and it does not read the script.

### The script and the routes

`db_script` is the in-place editing, installed like any component
(`topcoat ui add db_script --registry oxidt-notes`) and rendered once per
page, at the end of `<body>`. It is an inline `<script>`, as oxidt-ui's
`modal` is, so a Content Security Policy must allow it. Until it has started,
every form shows its Save button and works by a plain POST; once it runs it
sets `data-js` on `<html>`, which hides those buttons (`[[data-js]_&]:hidden`)
and shows the find-as-you-type boxes.

What the app provides:

- **The page.** Put the current view (grid, board, list or chart) in an element
  with `data-view-body`. After a change the script fetches the page's own URL
  and swaps `[data-view-bar]` (rendered by `db_toolbar`) and `[data-view-body]`
  for what the server renders now, so a filter, a sort or the toolbar's rules
  are always right.
- **Save feedback.** Every write reports what happened as one
  `oxidt-notes-status` event on `document` (cancelable), detail
  `{state, message, inline, retry, undo}`: `saving`; `saved` (only once no
  write is running or waiting; `message` when there is more to say);
  `refused` (`message`, also for a picker's failed search; `inline` when it
  already shows at the field);
  `conflict` (changed underneath; the choice shows at the field); `failed`
  (`retry()` sends it again); `notice` (the page opened with `?notice=`, such
  as a move to the trash, sent after the page's scripts have loaded; `undo` is
  `{data-undo-base on <body>, default /trash}/{id}/restore` from `?undo=`). The
  built-in listener writes it into an optional `<p id="save-status"
  role="status">` ("Saving…", "Saved", the refusal, a retry button); a host
  that shows its own feedback (a toast) calls `event.preventDefault()` and
  the built-in one stays quiet:

  ```js
  document.addEventListener("oxidt-notes-status", event => {
      event.preventDefault();
      const { state, message, retry } = event.detail;
      if (state === "saved") toast("Saved");
      else if (state === "failed") toast("Not saved", { action: ["Retry", retry] });
      else if (state === "refused" && !event.detail.inline) toast(message, { error: true });
  });
  ```
- **The routes.** The ones each component's doc comment lists, with these
  field names: a cell's fields are `p_{property}` (`db_field::field_name`,
  read with `value_from_form`, one per ticked option or linked row, a date's
  start then end); names are `name`, titles `title`; the property editor
  posts `action` and the fields listed on `db_property_edit`; add-property's
  fields are listed on `db_add_property` (a select's `options` one per line, so
  a name may hold a comma), a rollup's as `rollup_relation`,
  `rollup_property` and `rollup_function`; a filter posts `property`,
  `operator`, `value` and, to change an existing rule, its `index`;
  `…/filter/clear` (offered by an empty view whose filter hides every row)
  removes the view's rules; a sort posts `action` (`add` with `property` and
  `direction`, `up`/`remove` with `index`, or `clear`).
- **Column widths.** Dragging the right edge of a grid header (or Left and Right
  on it) posts `property` and `width` (pixels) to `{base}/views/{view}/width`
  when the drag ends. Change only that column in that view, keep the width
  within the bounds with `ViewColumn::new`, and answer as for any write; a
  refusal puts the column back. A table that does not name every property yet
  names them all first, as `ViewConfig::set_shown` does, so the columns keep
  their places. Only the script posts it: without script the edge is not there.
- **The formula check.** `{base}/formula` takes `expression` (and `property`
  when editing one) and answers `{"type": "number"}`, `{"error": "…"}` or `{}`
  for an empty expression, from `formula::preview`.
- **Broken dependencies.** Fill `EditContext::broken` with each formula or
  rollup that no longer works and why; the grid header and the Properties
  picker mark it, and its "…" menu says why. A view whose stored settings
  cannot be read goes there too, by its id: its tab is marked and its "…"
  menu says why (read it with the default settings, and save new ones only
  when that view is changed).
- **Data it cannot read.** Put each `UnreadableProperty` in
  `EditContext::unreadable`: the grid shows it as a marked, read-only column of
  the stored values, and the grid header and the Properties picker offer only
  "Delete property", which posts `action=delete` as usual. A cell whose stored
  value does not fit shows a warning marker with the raw text as its tooltip;
  `db_field` keeps that raw text in the field, marked `aria-invalid` and
  described by a note, so a plain POST of the unchanged form is refused rather
  than dropping it.
- **Dialogs.** A property editor opened as a page (`?edit=`) is a
  `<dialog class="modal modal-open" data-close-href=…>`: visible without
  script; with it, a real modal (`showModal`, focus trapped, Escape closes)
  that goes to `data-close-href` on close and returns focus to its opener.
- **New rows.** Answer the `{base}/rows` request from the script with
  `{"row": "<id>"}`. When the script then asks for the page with
  `keep=<id>`, show that row even if the view's filter hides it (core's
  `with_kept`), so a new row stays in sight while its title is written. A
  plain POST can redirect to the new row's page.
- **Changed underneath.** A field's editor (a grid cell, a row page's
  property, the row's title and body, a page's title and body) posts `base`:
  the `value_tag` of the value it showed. Refuse the save when the stored
  value's tag differs, unless the save stores what is there already (nothing
  is lost), and answer `{"conflict": true, "error": "Changed to 31 h while you
  were editing.", "keep": "Keep 31 h", "replace": "Use 50 h", "theirs": …,
  "base": "<tag now>"}`, worded by core's `conflict` (`theirs`: a title or a
  body in full). Answer a save with
  `{"base": "<tag now>"}`. Only that field is compared, so two people editing
  different fields never block each other, and one's own next save never goes
  stale. A body's form also posts `base_text`, the text its last save
  left (or the page loaded) with. When the body is stale and `base_text` came,
  merge it (`merge::merge(base_text, stored, body)`) in the same transaction as
  the check: when the edits touch different lines, store the result as the
  writer's normal save and answer `{"base": "<tag now>", "merged": "<the body
  now>"}`; the editor takes the other person's lines in place, keeping the caret
  and what was typed since, and the script sends `notice` (`merged: true`). The
  body's editor is `oxidt-markdown-editor` 0.7.1 or later, whose
  `editor.applyRemote` adds their lines without an undo step: undo and redo take
  back only the writer's own edits, so undoing cannot drop the other person's
  lines from the next save. When it cannot apply them now (an IME composition),
  or the writer has since typed over the same stretch, the editor is left as it
  is and the next save merges again on the server. With an older editor the
  script falls back to `editor.replace`, which works but makes their lines an
  undo step of the writer's.
  Edits of the same or neighbouring lines answer the conflict as before. Never
  merge titles or single values, nor saves without `base_text` (a plain form,
  an agent). Relations send no tag: their save merges against the current links.
  Without script, redirect with `?notice=` (said, not shown as an error). The
  no-JS "Save row" form posts the row's `revision` and `base_{field}` per
  field; when it is stale, come back to it with what was typed (`draft=`),
  the fields that changed named, and each one's current value under it.
- **The answers.** A request from the script carries
  `Accept: application/json`. Answer `{}` when the write is saved, or
  `{"error": "…"}`, still with status 200, when it is refused: say what to
  enter (`refusal`). Validate exactly as for a plain POST, which redirects
  (back with `?error=` when refused; the script removes `error=` from the
  address once it has shown it). A write that leaves the page (a row moved to
  the trash) may answer `{"done": "<url>"}`: the script goes there, as a plain
  POST's redirect would.
- **Moves to the trash.** Come back with `?notice=Moved to the trash.&undo=<id>`
  (the demo's `actions::trashed_at`), with and without script, and render the
  notice with an Undo button that posts to the restore route of that batch.
  Pass `trash: true` to `page_tree` when the app has a trash: its "…" menu then
  says "Move to trash" and that it can be restored; the default says the delete
  cannot be undone.
- **Picker choices.** A relation's or reference's picker gets a first page of
  choices from the app (`link_options`, 20 in the demo), with what the cell
  holds always among them. With `search: true` on `db_grid` and `db_row`, its
  find box asks `GET {base}/properties/{property}/options?q=` as you type and
  shows the answer, `{"items": [{"id", "title"}]}` (a first page, titles
  starting with the text first). Without script, `db_row` adds a plain search
  form per such property that asks the page again with `find=<property>&q=`,
  keeping the view's own parameters; the app gives that property's picker the
  matches as its first page.
- **History, trash and notices.** `version_history` takes the versions
  (`VersionEntry`: id, `VersionKind`, actor, the time as the app writes it),
  the picked one (`VersionShown`: title, whether it has text, a row's
  `RowSnapshot`), the row's database's properties, and three addresses:
  `close`, `link` (the dialog open; a version adds `&version=<id>`) and
  `restore` (`POST version=<id>`; restore by core's `restore_plan` and come
  back to `close` with `?notice=`). Its text is the app's `child` (the demo
  passes its editor with `readonly`). `trash_list` takes `TrashItem`s (id,
  kind, title, the time, how many went with it, a row's database) and `base`:
  `POST {base}/{id}/restore` restores the batch and goes to it with a notice,
  `POST {base}/{id}/purge` deletes it for good. `notice` takes the message
  and `undo`, the address its Undo button posts to (for a move to the trash,
  that batch's restore route). All three work without script; `db_script`
  opens the history as a modal and drops `notice=` and `undo=` from the
  address once shown.
- **`[[links]]`.** Put `data-page-links="<routes>"` (and `data-from="<page or
  row id>"`) on an element around a Markdown editor whose textarea carries
  `data-wiki-links` and `data-completion-triggers='["[["]'` (the editor's host
  hooks, oxidt-markdown-editor 0.7). The script answers them: `GET
  <routes>?q=` gives `{"items": [{"id", "title", "kind", "place"}]}` for `[[`
  completion in the editor's own menu, which writes `[[<id>]]`; `GET
  <routes>/resolve?targets=["…"]&from=` gives `{"<target>": {"title",
  "href"} | null}`, so each link shows as its target's current title and one
  that resolves to nothing stays plain text. Cmd/Ctrl+click opens a link
  while editing, a click in a read-only editor; coming back to the tab
  resolves the links again.
- Writes for one cell, field or form go out one at a time and in order; a
  newer state replaces one still waiting, so the latest always lands.
- A cell (`form[data-cell]`) saves on Enter or when its editor closes, Escape
  cancels, a pick saves at once; a refusal reopens the editor with the reason
  in `[data-cell-error]`. A value changed underneath by someone else keeps the
  editor open with what was typed and says what it is now, with two choices:
  keeping theirs is the default (primary, first), using yours the deliberate
  act (ghost). It is a status, not an error, tied to the field. Escape,
  clicking away or leaving keeps theirs; Enter does nothing until a choice is
  made. A title shows the same choices under it. A body's float at the foot
  of the window, so the text being typed does not move, with "Show theirs"
  (their version, read-only), then "Copy mine", "Use mine" and "Keep theirs,
  discard mine"; for prose nothing that discards it looks like the default,
  Escape and clicks elsewhere leave the choice open, and leaving the page asks
  first. A title follows the short-value rule. Both stop saving on their own
  until a choice is made. A
  `details[data-remember]` stays open or closed per key in this browser. A failed request (a server error, a lost
  connection) reopens it too, with what was typed and "Not saved", and the
  status offers a retry. In a table, Tab and Shift+Tab in a text editor save
  and move to the next or previous cell, and outside an editor the arrow keys
  move between cells, the header and "New row". A multi-select or relation picker stays open for
  more picks and the view catches up when it closes, so a row that stops
  matching the filter stays while you work in it, then leaves (the status
  says so).
- `form[data-autosave]` (titles, a column's name) saves 800 ms after the last
  change, on leaving it, on Enter and before the page goes away.
- Every refusal is tied to its field with `aria-invalid` and
  `aria-describedby`; every cell trigger and input has an accessible name.
- `[data-formula]` checks the formula 300 ms after typing and writes the result
  type or error into `[data-formula-status]`; `[data-rollup]` hides the
  properties and functions that do not fit the chosen relation and property.
- `form[data-json]` (add a property, a new row, a filter) keeps the form open
  with what was typed and the reason in `[data-form-error]` when refused; when
  saved it swaps the view in, reloads (`data-json="reload"`) or goes to
  `data-done`.
- A new row (`form[data-new-row]`): in a table it comes in at once, kept even
  if the filter hides it, with its title editor open; on a board or list it
  opens at `data-new-row` + its id. Once its title is saved the view decides
  by its filter again.
- `form[data-fields]` (a form whose fields save one by one; the demo's row page
  now uses `grid_cell` instead, and a conflict there shows as a refusal under
  the field without the two choices): each `[data-save]` holds one
  field and the URL it saves to, normally the cell route; its values go
  under their own names or under `data-save-as`. Text saves when it loses
  focus or on Enter, picks at once; a refusal shows under the field;
  `[data-computed][id]` values are swapped in after each save. Without the
  script the form's own button posts every field at once.
- Following a link while a write runs, or while typed text is not saved yet,
  waits until it has landed (at most 5 seconds), so leaving loses nothing.
- The property editor (`[data-property-edit]`) saves each control on its own
  and swaps itself in from `data-src` after an option change.
- `form[data-pick]` (Properties, Group by) submits on each tick and reopens
  its menu after the reload; a board card drags to another column through its
  own "Move to" form, keeping the board's scroll and focus; every popover is
  kept inside the window.

[Oxidt Icons](https://github.com/oxidt/oxidt-icons) supplies the components’ icons.
Enable its `topcoat` feature and Topcoat’s `icon` feature as shown above.
Use `icon(data: oxidt_icons::TABLE)` to draw one yourself. The icons inherit
the text colour and size.

Apps that render charts can pass `charts: true` to `db_toolbar` or `db_views`
to enable Chart in the add-view menu. The demo uses GenUI for rendering.
There is no gallery, calendar, timeline or form view yet, no
sub-groups on a board and no reordering of tabs, columns or cards.

## Agent access

`oxidt_notes_core::agent` is the contract an app offers AI agents, over MCP or
anything else. It has no MCP, HTTP or storage dependency and adds no rule of its
own: it turns the crate's rules into an agent's shape.

| Need | Use |
|---|---|
| The text to serve as MCP server instructions | `agent::GUIDE` |
| The note beside every `untrusted_content` | `agent::NOTICE` |
| A database as an agent reads it: each property's type, how a value is written, an example, options, a relation's target, read-only or not; the views' filter, sort, shown properties and grouping in words | `agent::describe` |
| A row's values by property name, in the form people type (option names, `"16 h"`, `"20%"`, `"2026-11-20/2026-11-24"`, linked rows as `{id, title}`); `{"invalid": raw}` and `{"unreadable": raw}` for stored data that does not fit | `agent::read_row`, `agent::read_value` |
| An agent's values by name as the row form's fields, merged into the row's current values; refuses unknown, ambiguous and computed properties and relation titles that match no row or several | `agent::form_fields` |
| Filter rules, sorts and columns by name, then read one page | `agent::filter`, `agent::sorts`, `agent::columns`, `query_page` |
| A property or option by name | `agent::find_property`, `agent::option_id` |
| A property spec (`{"name": "Hours", "type": "number", "unit": "h"}`) as the add-property form's fields, and the settings the form does not take | `agent::PropertySpec`, `agent::add_fields`, `agent::settings_after_add` |
| Settings as the property editor's edits; an option change as the option form; a type change named | `agent::Settings`, `agent::settings_edits`, `agent::OptionChange`, `agent::option_fields`, `agent::type_change` |
| A view by name; a view edit (filter, sorts, shown, grouping, widths, hidden columns) applied and validated | `agent::find_view`, `agent::ViewEdit`, `agent::edit_view`, `agent::view_type`, `agent::view_name` |

The input types (`PropertySpec`, `Settings`, `OptionChange`, `ViewEdit`, `AgentRule`, `AgentSort`)
derive `Deserialize`, and `schemars::JsonSchema` with the crate's `schemars` feature, so an MCP
server embeds them in its own inputs (`#[serde(flatten)] edit: ViewEdit`) and an agent reads their
doc comments as the field descriptions.

The contract:

- **Names and ids.** Agents can address properties, options and views by name
  or id. When properties share a name, `describe_database` lists their ids.
  Rows and column widths use those ids as keys, even when a query selects
  only one of the properties. An ambiguous lookup returns the candidate ids.
- **Values round trip.** What `read_row` gives, `form_fields` takes back. A
  computed number reads as a plain number.
- **Paging.** Pass `next_cursor` back as `cursor` on the same query. The demo
  resumes after the last row's sort values, position and id, even if an earlier
  row was inserted or deleted. A row whose own sort values change can move
  between pages. Restart without a cursor if the query changes or the cursor
  is invalid. Cursors encode the sort values, including those of hidden columns.
  Only sort on data the caller may read. Old numeric offsets still work with
  `agent::page` for fixed lists.
- **The app's row form validates.** `form_fields` gives the fields a row form
  posts; save them through the same function the form uses, so a refusal has the
  same words, names the property, and writes nothing (all or nothing per row).
- **Revisions.** A row, page or database update names the revision it read; a
  stale one writes nothing. The demo keeps a `revision` on rows and pages
  (migration `0006`) and databases (`0007`). Every write to a row moves it,
  including a link written from the other side of a two-way relation, which
  changes what the row shows; a one-way relation's targets show nothing and
  keep theirs. The no-JS row form posts it too.
- **Two steps for anything destructive.** Deletes, a type change and deleting an
  option some rows use first answer with what would go (the counts and
  dependents the UI's confirmations name) and change nothing; a second call with
  `confirm: true` does it.
- **Untrusted content.** Titles, values, bodies and names are people's writing:
  put them under `untrusted_content`, beside `NOTICE`.
- **Scope is the app's.** Every function is pure over what the app passes. The
  app authenticates the caller and hands over only what that caller may see and
  change, as its pages do.

### The demo's MCP server

`examples/demo` serves the contract at `/mcp` (rmcp, streamable HTTP), mounted
with axum beside the Topcoat pages (`src/agent.rs`). **It is unauthenticated:
the demo has no accounts, so anyone who reaches `/mcp` can read and change
everything, as on its pages. Keep it on localhost.** rmcp accepts only loopback
and `oxidt-notes-demo.localhost` as the `Host` (`MCP_HOSTS` adds more).

| Tool | Does |
|---|---|
| `list_tree` | Every page and database: id, kind, parent, title |
| `read_page` | A page (title, body, parent, children), a database (title, parent) or a row (title, body), with its revision, the body's `[[links]]` resolved and what links to it |
| `write_page` | Creates a page, or at a revision renames a page, database or row, replaces a page's or row's body, moves a page or database |
| `describe_database` | `agent::describe`: call it before reading or writing a database |
| `create_database` | A database with its properties in one call, all or none |
| `query_rows` | Filter, sort, columns, paging or a saved view by name; rows with revisions |
| `write_row` | Adds a row, or changes one at its revision, values by name, all or nothing |
| `edit_property` | Adds a property, or renames it, changes its settings, its type (dry run first) or its options |
| `edit_view` | Adds a view or changes its name, filter, sorts, shown properties (in order), column widths, board grouping and hidden columns |
| `delete` | A row, page, database, property or view: what would go first, then `confirm: true`. A row, page or database goes to the trash |
| `history` | A page's or row's versions; one version's content; restore it as a new version |
| `trash` | What was deleted (roots only); restore a batch; purge one (what would go first, then `confirm: true`) |

Each tool is a shim over the functions the pages use:
`links::save_row_form` for rows, `actions::create_property` and
`actions::apply_property` (the add-property and property-editor form
contracts) for properties, `edits` for type and option changes, core's
`ViewConfig` for views. Each description says whether a retry is safe.

To wire it into another app (Cadence's `src/server/mcp/` is the model):

1. Add one rmcp tool per operation you offer, each resolving the caller (API
   key or OAuth token) and its workspace first, then calling your repos with
   that scope, as your pages do.
2. Serve `agent::GUIDE` as the server instructions, `describe` from your
   database read, and `form_fields` into your row save.
3. Keep revisions on rows, pages and databases, and the two-step confirm on
   everything destructive.

### WebMCP: the page's tools in the person's browser

The optional `db_webmcp` component registers the agent tools for the page a person
has open on `document.modelContext`, for an agent driving their browser
([WebMCP](https://github.com/webmachinelearning/webmcp)), through
[webmcp-rs](https://github.com/hauju/webmcp-rs)' Topcoat bridge. Each call is a
JSON `POST` to one route the app writes, inside the signed-in person's request.
Install it only if you want it: it needs `webmcp-rs` (feature `topcoat`); the
other components do not.

- `agent::PageScope` (core) says which tools a page offers and which ids it
  fills in; a call's ids are filled in and any other id is refused:
  - a database: `describe_database`, `query_rows`, `write_row`,
    `edit_property`, `edit_view` (no `database_id`), `read_page` and `history`
    (for its rows only), `delete`, `trash`;
  - a row open as a page: `describe_database`, `read_page`, `write_page`,
    `write_row`, `history`, `delete` (that row), `trash`, all without ids;
  - a page: `read_page`, `write_page`, `history`, `delete` (that page),
    `trash`, without ids.
  `list_tree` and `create_database` are not offered: the page is the context.
- Their descriptions and schemas are the MCP tools' (from the same input
  types), with the filled-in ids left out and one sentence added saying so.
  A call runs the MCP tool's own function after `PageScope::arguments`, so the
  rules are the same: values by name, `untrusted_content`, revisions, the trash
  with its preview for large moves, two steps for what is permanent.
- The route (the demo's `/page-tools?database=&row=` or `?page=`) takes
  webmcp-rs' `ToolCall` `{name, arguments}` and answers its `ToolResult`: the
  MCP tool's JSON answer as text, or `isError` with the refusal.
- After a tool that changes something answers, `db_webmcp` sends
  `oxidt-notes-changed` and `db_script` shows the page as it is now (the view,
  the sidebar tree, titles and bodies unless the person is typing in them; a
  page that is gone loads again): the agent and the person share the screen.
- Leaving the page ends its tools: the next page registers its own (the bridge
  replaces the set), and a call still running finishes on the server but its
  answer has no page to reach.

rmcp's schemas (through schemars) write an optional field as
`"type": ["string", "null"]`. Claude and OpenAI tool calling take that; the MCP
inspector warns that a client mapping schemas onto a single-`type` dialect,
such as Gemini's OpenAPI-subset function declarations, may reject it; that is
not yet checked against a Gemini client.

## Demo app

`examples/demo` is a small Notion-like app in oxidt-ui's default theme.
The demo uses [GenUI v0.6.1](https://github.com/oxidt/genui/tree/v0.6.1) from GitHub. The core, component registry and gallery build independently.

Choose **+ → Chart** for a new view. To start from an existing view with a
visible numeric property, use **… → Preview chart → Save as chart**. The new
view copies the filters, sort order and visible properties. Changes to the
chart leave the source view alone.

Choose **Bar** or **Line**, pick a numeric property or **Row count**, then
press **Save**. Group by text, select or status to see a sum, average or
row count per group. Groups follow their first occurrence in the sorted rows.
Sums and averages skip blanks and include zero. The chart includes all
matching rows in the calculation and displays up to 50 points with a count
of those omitted. Hiding or removing the metric switches to row counts.
Hiding or removing the grouping property clears the grouping.

- `src/store.rs`: six tables and plain SQL. It knows none of the rules.
- `src/actions.rs`: the database POSTs; each validates with the core crate,
  then stores.
- `src/table.rs`: the database screen, full width: `page_header`,
  `db_toolbar`, then the current view
  (`?view={id}`, the first by default) as `db_grid`, `db_board`, `db_list`
  or a chart from `src/report.rs`. Each view keeps its own filter, sort, shown properties and
  grouping; every view config is repaired against the properties when it is
  read, and saved repaired when a property is deleted. A row's "Open" (or a
  card or list line) shows it as a page: its title and fields save in place
  (with `db_script`; one "Save row" posts them all at once, all or nothing,
  without it), and below them a body written like a page's. The way back,
  named after the database, returns to the view it was opened from. Move and Delete database sit in the "…".
- `src/pages.rs`: the page screen, one reading column: the path, the title
  and icon, the body, and what is inside the page (one "+" adds a page or a
  database). Move, Version history and Move to trash sit in the "…" at the top
  right; "Linked from" follows the body when anything links here.
- `src/main.rs`: the frame, with the `page_tree` sidebar (a drawer with a
  dimmed backdrop on phones; the tree scrolls on its own so Trash stays at the
  bottom), Geist and Newsreader loaded from Fontsource.
- `assets/notes.js`: only the Markdown editor's styling; in-place editing
  comes from the registry's `db_script`.

You write in place. The page body is always an
[oxidt-markdown-editor](https://github.com/oxidt/oxidt-kit) field, made
chromeless so writing looks like reading; there is no edit mode and no Save
button. With `db_script`:

- titles and the body save 800 ms after the last change, when you leave the
  field, and before you leave the page; the top right reads "Saving…",
  "Saved", or "Not saved — retry" (a button) when the request failed;
- a cell saves on Enter or when you leave it, Escape cancels, and a select,
  status, multi-select or checkbox saves on the pick. The page does not
  reload: the view is swapped in from the server's answer, formulas, filter
  and sort included.
  A refused value keeps the editor open with what you typed and the reason
  from `refusal` under it ("The end date is before the start date.");
- the add-property menu filters its types as you type;
- a tick in the Properties picker or a pick in Group by submits at once, and
  the picker opens again after the reload so several can be ticked;
- a board card can be dragged to another column; the drop submits the card's
  own "Move to" form for that column, through the same cell-save route, and
  the board is swapped in without a reload.

The script asks for JSON (`Accept: application/json`); the routes answer `{}`
or `{"error": …}` and validate exactly as for a plain POST.

Without the script everything still works through form POSTs except dragging
cards: cell editors and pickers show a Save button, titles save on Enter, the
body has a "Save text" button, cards move through their "…" menu, and a
refused value comes back as a message at the top of the screen. A plain POST
returns to the view it came from (read from the referrer).

Task checkboxes and quote styling come with oxidt-markdown-editor 0.6.1 and the
link hooks with 0.7.0, which the demo pins. To build against a local oxidt-kit checkout,
add a git-ignored `examples/demo/.cargo/config.toml` with a `[patch]` for
`oxidt-markdown-editor` and run `cargo update -p oxidt-markdown-editor` there.

It covers text, number, select, multi-select, status, date, checkbox, URL,
email, phone, formula, relation and rollup properties, table, board, list and chart
views, row search, and pages that nest with databases. It has no accounts,
workspace-wide search or tables inside a page body.
Migration `0002_pages.sql` adds pages and puts existing databases at the top
level. Migration `0003_views.sql` moves each database's one view into a
`views` table as its first "Table" view and drops `databases.view`; a
database always keeps at least one view. Migration `0004_links.sql` adds the
`links` table, and `0005_row_bodies.sql` a Markdown `body` for each row
(`has_content` says whether it has one).

References (`references`): a property whose cells point at things the app owns
outside its databases, by id, such as Cadence's issues or the demo's pages:

- a relation links rows of a database in this system (its links are stored
  apart and can pair with a property on the other side); a reference names
  entities this crate knows nothing of: its ids are the cell's stored value
  (`["<id>"]`, at most 100, or one with `limit: "one"`), there is no other
  side, and no rollup reads it (a rollup reads properties of rows; a
  reference's targets have none here);
- the app resolves the ids per reader into the `related_pages` it already
  passes, with `key` (its own key, such as `ENG-12`) and `href` (where the
  target opens); a missing, trashed or unreadable target is left out and the
  cell reads as if it were not there, as `[[links]]` do. It offers the
  picker's choices in `link_options` under the property's id, and names what a
  reference can point at in `EditContext::references`;
- it filters by "contains" on what it shows and does not sort; the agent writes
  it by the app's key or id (`form_fields`' `find_reference`, which also checks
  the reader may see it) and reads it back as `{id, key, title}`. The demo's
  references point at its pages.

Every property type has its own name in menus and the property editor (no
"Other"): title, text, number, select, multi-select, status, date, checkbox,
URL, email, phone, formula, relation and rollup are edited there; reference
shows what it points at; person, files & media, unique ID, created and last
edited time and by, and button are named and marked "filled in by the app",
with only a rename.

Relations and rollups:

- each link is stored once, under the primary property of its pair; the
  synced side reads the same links turned round. A relation's value is never
  in `row_values`. Purging a row or a database, or deleting a property, deletes its
  links (foreign keys); trashing hides them;
- "also show on the other database" adds the synced property to the target,
  named after this database ("… (other side)" within one database). Deleting
  either side leaves the other as a one-way relation that keeps the pair's
  links (they move to it when the primary goes). When the primary links one
  row at most, linking a row from the other side drops its old link;
- link writes and pair splits take one lock per pair of databases
  (`store::set_links`, `store::delete_property`) and re-read the relation under
  it, so "one row at most" holds and no link is lost to a concurrent delete.
  A write names its database; a row, property or linked row of another
  database is a 404 and writes nothing;
- a row form's relation fields write only what they changed against what the
  form showed (`relations::edited`): an unchanged field never writes or fails.
  The 100-link limit applies to what a changed field leaves; a synced side may
  hold more, collected one link at a time from the other database;
- a page read (`src/read.rs`) loads each target database once, and the
  targets' targets once more, computes those first, then the page's own rows,
  so a rollup reads its targets' rollups and formulas, and those read their own
  targets' stored values and formulas. A rollup one level further down reads
  as empty;
- a rollup whose relation or target property was deleted, or whose target
  database was deleted, shows empty cells; a relation whose target database was
  deleted shows nothing and cannot be edited. Their header menu says which
  target is gone;
- rollups that give a number are right-aligned, like numbers and formulas;
- relations filter by "contains" on the linked titles; core does not sort by a
  relation. Rollups filter and sort by their result;
- a relation cell edit, a card move or any cell save swaps the row (for a
  relation, the whole view, since the other side can change) in with fresh
  rollups and formulas.

Numbers and property edits:

- a percent is typed as 20 and stored as the fraction 0.2, which formulas and
  rollups read (`numbers::parse_text`, `numbers::edit_text`; the decimal point
  moves in the text, so `12.5` → `0.125` → `12.5` without binary noise). Filter
  values are read the same way: "is more than 20" on a percent means 20% and its
  chip reads "is more than 20%". Rows typed before this rule stored what was
  typed (20 for 20%) and are not migrated;
- every number field accepts spaces, a sign, a comma or a dot as the decimal
  mark, the property's unit (`12 kg`), `%` on a percent and the currency's
  symbol or code. One separator is always the decimal mark (`1,234` is 1.234);
  with both, the last one is (`1.234,50` and `1,234.50` are 1234.5); repeated
  separators and spaces group thousands in threes; anything else is refused;
- currency: EUR, USD, GBP, JPY as `€1,234.50`, `$…`, `£…`, `¥1,235` (no
  decimals by default), CHF as `CHF 1,234.50`, other codes after the amount
  (`1,234.50 SEK`). A unit (up to 12 characters) shows after a plain number
  with a thin space (`16 h`); fixed decimals (0 to 6) round halves away from
  zero. A sum, average, median, min, max or range rollup shows its target's
  format; counts do not; share functions stay percent;
- dates show in their property's format: `Nov 9, 2026` (default), `2026-11-09`
  or relative (Today, Tomorrow, Yesterday), with 24 or 12 hour times, in the
  zone `notes_text::time_zone` returns (UTC as installed).
  Created and last edited time take the same two settings (by default
  `Oct 27, 2026 07:33`), and a rollup's or formula's dates show in the default
  format; exports and agents keep them as stored (RFC 3339, `start/end`);
- with `db_script`, every control of the editor saves on its own, in place
  (selects and checkboxes on change, text fields on leaving them or Enter), a
  refusal shows under its field, and an option change swaps in the editor as
  the server renders it; the table catches up when the menu or dialog closes.
  Without script a settings form carries the name too, so one Save keeps both;
  a saved setting goes back to the table and a refusal or an option edit to the
  editor as a dialog (`?edit=`). Adding a property, a new row, a filter and a
  row's form answer `db_script` as JSON, so a refusal keeps the form open with
  what was typed; without script the page reloads with the reason at the top.
  The script drops `error=` from the address after showing it, so a reload is
  clean;
- option deletes, type changes and relation changes run in one transaction
  (`src/edits.rs`); afterwards formulas reading the property get their new
  result type and every view drops the rules, sorts and groupings
  that no longer fit. A type change is offered between text, number, select,
  multi-select, status, date, checkbox, URL, email and phone; `?change=&to=`
  shows the dry run (values that convert, values cleared) before it applies. A
  number becomes the text it shows (`20%`); text that does not parse is
  cleared. "One row at most" is refused while a cell links more; the other side
  of a pair sets nothing and says so.

Version history, conflict copies and trash (migrations `0008_versions.sql`,
`0009_trash.sql`; both add tables or nullable columns, so existing data stays
as it is):

- every save of a page or row records a version in the save's transaction,
  with the actor the app supplies (the demo: "You" on its pages, "Agent" over
  `/mcp`). Saves by one actor within 5 minutes of a version's first save fold
  into it (`history::folds`); restores and conflict copies never fold. A page
  or row keeps its last 100 versions;
- a row's version holds its title, body and typed values; relations (links
  change from both sides) and computed values are not kept. Restoring one
  writes each value whose property existed then; a property added since is
  left alone, and one deleted since or whose old value no longer fits its type
  keeps what it has, and the restore says so. A restore adds a version; the
  history is never rewritten;
- a title or body that loses a conflict is kept as a "Conflict copy" version,
  so Keep theirs destroys nothing. Field values get no copy: they are short,
  their old value is named on the choice, and the row's versions hold it;
- delete moves a page with its active descendants, a database, or a row to the
  trash as one batch (`trash_root_id`); something trashed earlier keeps its own
  batch. Only batch roots are listed (`/trash`); restore and purge act on the
  exact batch. A root whose parent page is gone or trashed restores at the top
  level and says so; a row waits for its trashed database. Purge exists only
  in the trash, after a confirmation; nothing purges on a schedule;
- a move to the trash says what went ("Moved “Plan” and the 3 pages and
  databases inside it to the trash.") with Undo (which restores the batch), the
  same with and without script. That notice is the confirmation: a row, a page
  with nothing inside and an empty database move at once from their menu
  item; a page with pages or databases inside and a database with rows ask
  first, since the notice alone would undersell what goes. The agent's
  `delete` follows the same line (a database nothing links to counts as empty). Menus say "Move to trash" for
  rows, pages and databases and keep "Delete" for what is gone for good
  (properties, views, options, "Delete forever" in the trash);
- trashed things are invisible to every ordinary read: the tree, pages,
  databases, rows (through the `active_rows` view), the relation pickers,
  rollup inputs and every agent tool. A link to a trashed row is hidden, not
  removed: it is back on restore, and editing the other side keeps it. A
  two-way pair becomes one-way only when the database is purged. Properties and
  views are still deleted for good.

Links between pages (`page_links`, `src/wiki.rs`):

- `[[Title]]` or `[[id]]`, with an optional `|label`, in page and row bodies,
  pointing at pages, databases and rows. Code, existing links, images,
  autolinks and HTML hold no links; `\[[` is literal. A link whose target is
  missing, trashed or unreadable stays the literal text;
- an id names its target, so a link by id survives a rename; `[[`
  completion writes ids. A title ignores case; when several share it, the
  nearest in the tree wins (fewest steps through the closest common parent, a
  row's parent being its database), then the oldest;
- the version history shows a body with its links as links to the targets'
  current titles; a page or row lists "Linked from" (the pages and rows that
  link to it) under its text, only when there are any. Bodies are scanned on
  each read; nothing about links is stored;
- while writing, a link shows as its target's current title, as one unit;
  the cursor entering it (a click, or an arrow key from its edge) shows the
  source. Without script the body is a textarea showing `[[<id>]]`, so the
  page lists "Links in this text" by title in a `<noscript>`.

A Dioxus app uses `oxidt-notes-core` only: `cell_display` gives each cell as
data to render in RSX.

## Checks

```sh
just quickstart # generate examples/quickstart/target/quickstart.html
just ask        # local GenUI prompt demo at http://127.0.0.1:3102
just check     # fmt, topcoat fmt, clippy, tests, gallery, quickstart and demo (needs Postgres)
just browser   # mobile and desktop demo checks in a fresh SQLx database
just gallery   # https://oxidt-notes.localhost
just demo      # https://oxidt-notes-demo.localhost
```

`just browser` uses Bun, `agent-browser` with Chromium installed, and the
demo's `examples/demo/.env` Postgres connection. It bundles the demo assets
and starts the app on a temporary loopback port for the duration of the test.

The core tests include Orbit cases for filtering, sorting, board columns,
searching visible cell text and rollup calculations. See `NOTICE` for the
source revisions.

To measure a view read in memory at 1,000 and 5,000 rows, run

```sh
cargo test --release -p oxidt-notes-core --test compute scale_view_read -- --ignored --nocapture
```

The benchmark reports median and p95 times over 20 runs for computing two
rollups and five formulas, then filtering and sorting by computed values to
return the first 50 rows with a cursor.
It excludes storage, fixture setup and rendering.

## Origin

`crates/core` is ported from [Orbit](https://github.com/coollabsio/orbit)
(Apache-2.0). See `NOTICE` for the commit and the changes.
