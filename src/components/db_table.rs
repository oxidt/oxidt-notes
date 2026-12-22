use std::collections::{BTreeMap, HashMap};

use oxidt_notes_core::{
    CellDisplay, DatabaseRow, DatabaseView, Id, Member, NumberFormats, Property, PropertyKind,
    PropertyType, RelatedPage, cell_display_in, view_properties,
};
use topcoat::{
    Result,
    context::Cx,
    view::{Attributes, View, ViewExt, class, component, view},
};

/// For a caller that passes no rollup number formats.
static NO_FORMATS: std::sync::LazyLock<NumberFormats> =
    std::sync::LazyLock::new(NumberFormats::new);
use super::db_cell::db_cell;
use super::notes_text::{t, time_zone};

/// A database as a read-only table: the view's visible columns in order, one row each.
///
/// Pass rows that are already filtered and sorted (`oxidt_notes_core::query_rows`) and have
/// their computed values (`oxidt_notes_core::compute`). `people` and `related_pages` are those
/// of the same read. `row_href` is the start of a row's link, completed with the row id
/// (`/rows/` gives `/rows/{id}`); without it titles are plain text. A row
/// without a title shows "Untitled". `number_formats` gives rollups the format of the
/// numbers they read. `attrs` are forwarded to the `<table>`, with extra classes added to its classes.
///
/// ```ignore
/// view! {
///     db_table(
///         properties: &properties,
///         view: &view,
///         rows: &rows,
///         people: &people,
///         related_pages: &related_pages,
///         row_href: Some("/rows/")
///     )
/// }
/// ```
#[component]
pub async fn db_table(
    cx: &Cx,
    properties: &[Property],
    view: &DatabaseView,
    rows: &[DatabaseRow],
    people: &HashMap<Id, Member>,
    related_pages: &BTreeMap<String, RelatedPage>,
    #[default] row_href: Option<&str>,
    #[default] number_formats: Option<&NumberFormats>,
    #[default] mut attrs: Attributes,
) -> Result<impl View> {
    let formats = number_formats.unwrap_or(&NO_FORMATS);
    let columns = view_properties(properties, view);
    let wrap = if view.config.wrap_cells {
        "whitespace-normal break-words"
    } else {
        "max-w-xs truncate"
    };
    Ok(view! {
        <table class=(class!("table table-sm", attrs.remove("class"))) (attrs)>
            <thead>
                <tr>
                    for property in &columns {
                        <th scope="col" class=(numeric(&property.kind))>
                            (&property.name)
                        </th>
                    }
                </tr>
            </thead>
            <tbody>
                for row in rows {
                    <tr>
                        for property in &columns {
                            let display = cell_display_in(
                                property,
                                row,
                                people,
                                related_pages,
                                formats,
                                &time_zone(cx),
                            );
                            <td class=(class!(wrap, numeric(&property.kind)))>
                                if property.kind != PropertyKind::Title {
                                    db_cell(display: &display)
                                } else if let Some(href) = row_href {
                                    <a
                                        href=(format!("{href}{}", row.id))
                                        class="font-medium hover:underline"
                                    >
                                        (title(cx, &display))
                                    </a>
                                } else {
                                    <span class="font-medium">(title(cx, &display))</span>
                                }
                            </td>
                        }
                    </tr>
                }
            </tbody>
        </table>
    }
    .boxed())
}

/// Number columns align to the end, header included: numbers, and formulas and rollups that
/// give one.
fn numeric(kind: &PropertyKind) -> &'static str {
    if kind.filter_type() == PropertyType::Number {
        "text-end"
    } else {
        ""
    }
}

fn title(cx: &Cx, display: &CellDisplay) -> String {
    match display {
        CellDisplay::Text(text) => text.clone(),
        _ => t(cx, "Untitled"),
    }
}
