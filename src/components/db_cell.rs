use oxidt_notes_core::{CellDisplay, OptionColor};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::notes_text::{t, t_core, t_date, t_number};

/// What an invalid cell says, for people and screen readers.
// Labels: English keys, translated where they are shown (`notes_text::t`).
pub const NOT_VALID: &str = "Stored value is not valid";

/// The badge classes of an option colour, readable in the light and the dark theme.
pub fn tag_class(color: OptionColor) -> &'static str {
    match color {
        OptionColor::Default => "badge badge-sm border-transparent bg-base-300 text-base-content",
        OptionColor::Gray => {
            "badge badge-sm border-transparent bg-zinc-500/15 text-zinc-700 dark:text-zinc-300"
        }
        OptionColor::Brown => {
            "badge badge-sm border-transparent bg-amber-800/15 text-amber-900 dark:text-amber-200"
        }
        OptionColor::Orange => {
            "badge badge-sm border-transparent bg-orange-500/15 text-orange-700 dark:text-orange-300"
        }
        OptionColor::Yellow => {
            "badge badge-sm border-transparent bg-yellow-500/20 text-yellow-800 dark:text-yellow-200"
        }
        OptionColor::Green => {
            "badge badge-sm border-transparent bg-green-500/15 text-green-700 dark:text-green-300"
        }
        OptionColor::Blue => {
            "badge badge-sm border-transparent bg-blue-500/15 text-blue-700 dark:text-blue-300"
        }
        OptionColor::Purple => {
            "badge badge-sm border-transparent bg-purple-500/15 text-purple-700 dark:text-purple-300"
        }
        OptionColor::Pink => {
            "badge badge-sm border-transparent bg-pink-500/15 text-pink-700 dark:text-pink-300"
        }
        OptionColor::Red => {
            "badge badge-sm border-transparent bg-red-500/15 text-red-700 dark:text-red-300"
        }
    }
}

/// What a cell shows, as words: for a control's accessible name ("Hours: 16 h", "empty").
#[must_use]
pub fn display_text(cx: &Cx, display: &CellDisplay) -> String {
    match display {
        CellDisplay::Number(number) => t_number(cx, number),
        CellDisplay::Text(_) | CellDisplay::Tags(_) | CellDisplay::Link { .. } => display.words(),
        CellDisplay::Date(date) => t_date(cx, date),
        CellDisplay::Error(message) => {
            t(cx, "error: {message}").replace("{message}", &t_core(cx, message))
        }
        other => t_core(cx, &other.words()),
    }
}

/// One database cell, read-only.
///
/// Get `display` from `oxidt_notes_core::cell_display_in`, which resolves option names and
/// colours, member names, related row titles and number formats. An empty cell renders
/// nothing. A stored value that does not fit its property shows a warning marker with the raw
/// text as its tooltip; the row's form shows it in full (`db_field`). A long word breaks
/// instead of widening what it is in. With `plain`, a link shows as text: pass it inside a
/// link, as a link cannot hold another.
///
/// ```ignore
/// let zone = time_zone(cx);
/// let display = cell_display_in(property, row, &people, &related_pages, &number_formats, &zone);
/// view! { <td>db_cell(display: &display)</td> }
/// ```
#[component]
pub async fn db_cell(cx: &Cx, display: &CellDisplay, #[default] plain: bool) -> Result<impl View> {
    Ok(view! {
        match display {
            CellDisplay::Empty => {

            }
            CellDisplay::Text(text) => {
                <span class="[overflow-wrap:anywhere]">(text)</span>
            }
            CellDisplay::Link { label, .. } if plain => {
                <span class="[overflow-wrap:anywhere]">(label)</span>
            }
            CellDisplay::Number(number) => {
                <span class="tabular-nums">(t_number(cx, number))</span>
            }
            CellDisplay::Date(date) => {
                <span>(t_date(cx, date))</span>
            }
            CellDisplay::Tags(tags) => {
                <span class="flex flex-wrap gap-1">
                    for tag in tags {
                        <span class=(tag_class(tag.color))>(&tag.name)</span>
                    }
                </span>
            }
            CellDisplay::Checkbox(checked) => {
                <input
                    type="checkbox"
                    class="checkbox checkbox-sm pointer-events-none"
                    checked=(*checked)
                    tabindex="-1"
                    aria-readonly="true"
                >
            }
            CellDisplay::Link { href, label } => {
                <a
                    href=(href)
                    class="link [overflow-wrap:anywhere]"
                    rel="noopener noreferrer nofollow"
                >
                    (label)
                </a>
            }
            CellDisplay::Error(message) => {
                <span class="text-error" title=(t_core(cx, message))>
                    (t(cx, "Error"))
                </span>
            }
            CellDisplay::Invalid(raw) => {
                <span
                    title=(format!("{}: {raw}", t(cx, NOT_VALID)))
                    class="inline-flex text-warning"
                >
                    icon(data: oxidt_icons::WARNING, label: t(cx, NOT_VALID))
                </span>
            }
        }
    }
    .boxed())
}
