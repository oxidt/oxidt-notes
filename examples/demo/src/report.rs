//! GenUI draws the current view's series, either in a preview or a saved chart.
use oxidt_genui::{
    topcoat::view_card,
    view::{MAX_ROWS, View as Chart},
};
use oxidt_notes_core::{
    DatabaseRow, Id, NumberFormats, Property,
    chart::{self, Aggregate, ChartConfig, ChartKind},
    number_config, numbers,
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use crate::components::notes_text::t;

#[component]
pub async fn preview(
    cx: &Cx,
    base: &str,
    source: Id,
    back: &str,
    title: &str,
    metric: Id,
    metrics: &[&Property],
    properties: &[Property],
    rows: &[DatabaseRow],
    formats: &NumberFormats,
) -> Result<impl View> {
    let config = ChartConfig {
        metric: Some(metric),
        ..ChartConfig::default()
    };
    Ok(view! {
        <section class="grid min-w-0 max-w-xl grid-cols-1 gap-5 wrap-anywhere">
            <div class="flex items-center justify-between">
                <a
                    href=(back)
                    class="flex w-fit items-center gap-1 text-sm text-base-content/60 hover:text-base-content"
                >
                    icon(data: oxidt_icons::LEFT)
                    (t(cx, "Back"))
                </a>
                <form method="post" action=(format!("{base}/views"))>
                    <input type="hidden" name="type" value="chart">
                    <input type="hidden" name="source" value=(source.to_string())>
                    <input type="hidden" name="metric" value=(metric.to_string())>
                    <button class="btn btn-sm max-sm:btn-md" type="submit">
                        (t(cx, "Save as chart"))
                    </button>
                </form>
            </div>
            <h1 class="font-serif text-4xl font-medium">(title)</h1>
            if metrics.len() > 1 {
                <nav aria-label=(t(cx, "Property")) class="flex flex-wrap gap-1">
                    for property in metrics {
                        <a
                            href=(format!("{back}&chart={}", property.id))
                            aria-current=((property.id == metric).then_some("page"))
                            class=(if property.id == metric {
                                "btn btn-sm max-w-full max-sm:btn-md"
                            } else {
                                "btn btn-ghost btn-sm max-w-full max-sm:btn-md"
                            })
                        >
                            <span class="truncate">(&property.name)</span>
                        </a>
                    }
                </nav>
            }
            series(config: config, properties: properties, rows: rows, formats: formats)
        </section>
    }
    .boxed())
}

#[component]
pub async fn saved(
    cx: &Cx,
    action: &str,
    config: ChartConfig,
    properties: &[Property],
    shown: &[&Property],
    rows: &[DatabaseRow],
    formats: &NumberFormats,
) -> Result<impl View> {
    let select = "select select-sm w-full max-sm:min-h-10 max-sm:text-base";
    Ok(view! {
        <section
            class="grid grid-cols-1 gap-5 py-5 wrap-anywhere lg:grid-cols-[minmax(0,1fr)_15rem] [&_figure]:max-w-none"
        >
            <form
                method="post"
                action=(action)
                data-chart-settings=""
                class="grid grid-cols-2 content-start gap-3 text-sm lg:order-last lg:grid-cols-1 lg:border-s lg:border-base-300 lg:ps-5"
            >
                <input type="hidden" name="action" value="chart">
                <fieldset
                    aria-label=(t(cx, "Chart type"))
                    class="col-span-full grid grid-cols-2 gap-1 rounded-field bg-base-200 p-1"
                >
                    for (kind, name, label) in [
                        (ChartKind::Bar, "bar", t(cx, "Bar")),
                        (ChartKind::Line, "line", t(cx, "Line")),
                    ] {
                        <label
                            class="cursor-pointer rounded-field p-1.5 text-center has-checked:bg-base-100 has-checked:shadow-sm has-focus-visible:outline-2"
                        >
                            <input
                                type="radio"
                                name="kind"
                                value=(name)
                                checked=(config.kind == kind)
                                class="sr-only"
                            >
                            (label)
                        </label>
                    }
                </fieldset>
                <label class="grid min-w-0 gap-1">
                    (t(cx, "Value"))
                    <select class=(select) name="metric">
                        <option value="">(t(cx, "Row count"))</option>
                        for property in shown.iter().filter(|p| chart::numeric(&p.kind)) {
                            <option
                                value=(property.id.to_string())
                                selected=(config.metric == Some(property.id))
                            >
                                (&property.name)
                            </option>
                        }
                    </select>
                </label>
                <label class="grid min-w-0 gap-1">
                    (t(cx, "Group by"))
                    <select class=(select) name="group_by">
                        <option value="">(t(cx, "None"))</option>
                        for property in shown
                            .iter()
                            .filter(|p| chart::groupable(&p.kind)) {
                            <option
                                value=(property.id.to_string())
                                selected=(config.group_by == Some(property.id))
                            >
                                (&property.name)
                            </option>
                        }
                    </select>
                </label>
                <label
                    class="grid min-w-0 gap-1 [form:has(option[value='']:checked)_&]:hidden"
                >
                    (t(cx, "Calculation"))
                    <select class=(select) name="aggregate">
                        <option value="sum">(t(cx, "Sum"))</option>
                        <option
                            value="average"
                            selected=(config.aggregate == Aggregate::Average)
                        >
                            (t(cx, "Average"))
                        </option>
                    </select>
                </label>
                <button
                    type="submit"
                    class="btn btn-primary btn-sm self-end max-sm:btn-md col-span-full"
                >
                    (t(cx, "Save"))
                </button>
            </form>
            <div class="min-w-0">
                series(
                    config: config,
                    properties: properties,
                    rows: rows,
                    formats: formats
                )
            </div>
        </section>
    }
    .boxed())
}

#[component]
async fn series(
    cx: &Cx,
    config: ChartConfig,
    properties: &[Property],
    rows: &[DatabaseRow],
    formats: &NumberFormats,
) -> Result<impl View> {
    let metric = properties.iter().find(|p| Some(p.id) == config.metric);
    let group = properties.iter().find(|p| Some(p.id) == config.group_by);
    let format = metric
        .and_then(|p| number_config(p, formats))
        .cloned()
        .unwrap_or_default();
    let mut heading = metric.map_or_else(|| t(cx, "Row count"), |p| p.name.clone());
    if let Some(unit) = numbers::suffix_hint(&format) {
        heading = format!("{heading} ({unit})");
    }
    let points = config.points(properties, rows);
    let count = points.len();
    let caption = if let Some(group) = group {
        let calculation = match (metric, config.aggregate) {
            (None, _) => t(cx, "Row count"),
            (_, Aggregate::Sum) => t(cx, "Sum"),
            (_, Aggregate::Average) => t(cx, "Average"),
        };
        t(cx, "{calculation} by {property}")
            .replace("{calculation}", &calculation)
            .replace("{property}", &group.name)
    } else if metric.is_none() {
        t(cx, "All rows")
    } else {
        t(cx, "{count} of {total} rows with a value")
            .replace("{count}", &count.to_string())
            .replace("{total}", &rows.len().to_string())
    };
    let blank = match (group, metric) {
        (Some(p), _) => t(cx, "No {0}").replace("{0}", &p.name),
        (_, None) => t(cx, "All rows"),
        _ => t(cx, "Untitled"),
    };
    let chart = Chart {
        kind: match config.kind {
            ChartKind::Bar => "bar",
            ChartKind::Line => "line",
        }
        .to_owned(),
        title: heading,
        columns: vec![t(cx, "Row"), caption],
        rows: points
            .into_iter()
            .take(MAX_ROWS)
            .map(|(name, value)| {
                vec![
                    name.unwrap_or_else(|| blank.clone()),
                    numbers::edit_text(value, &format),
                ]
            })
            .collect(),
        more: count.saturating_sub(MAX_ROWS),
        icons: vec![],
    };
    Ok(view! {
        if count == 0 {
            <p class="text-sm text-base-content/60">
                (t(cx, "No numeric values in this view."))
            </p>
        } else {
            (view_card(cx, chart, str::to_owned, |text| t(cx, text)))
        }
    }
    .boxed())
}
