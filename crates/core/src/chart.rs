//! A chart reads the same filtered, sorted rows as a table. Group order follows
//! the first occurrence in that order. The renderer can limit the finished series.
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{DatabaseRow, Id, Property, PropertyKind, PropertyType, ViewConfig, ViewType, board};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    #[default]
    Bar,
    Line,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aggregate {
    #[default]
    Sum,
    Average,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChartConfig {
    pub kind: ChartKind,
    /// Without a metric, count rows, including those with no values.
    pub metric: Option<Id>,
    /// Without a group, plot one value per row or a single total row count.
    pub group_by: Option<Id>,
    pub aggregate: Aggregate,
}

pub fn numeric(kind: &PropertyKind) -> bool {
    kind.filter_type() == PropertyType::Number
}

pub fn groupable(kind: &PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Text | PropertyKind::Select(_) | PropertyKind::Status(_)
    )
}

impl ChartConfig {
    pub(crate) fn remove(&mut self, id: Id) {
        self.metric = self.metric.filter(|key| *key != id);
        self.group_by = self.group_by.filter(|key| *key != id);
    }

    /// Numeric blanks do not contribute to a sum or an average. An empty
    /// category stays distinct from a literal label such as "No team".
    #[must_use]
    pub fn points(
        &self,
        properties: &[Property],
        rows: &[DatabaseRow],
    ) -> Vec<(Option<String>, f64)> {
        let metric = self.metric.map(|id| id.to_string());
        let value = |row: &DatabaseRow| match &metric {
            Some(key) => row.values.get(key)?.as_f64(),
            None => Some(1.0),
        };
        let Some(id) = self.group_by else {
            if metric.is_none() {
                return vec![(None, rows.len() as f64)];
            }
            return rows
                .iter()
                .filter_map(|row| {
                    let number = value(row)?;
                    Some(((!row.title.is_empty()).then(|| row.title.clone()), number))
                })
                .collect();
        };
        let Some(property) = properties.iter().find(|p| p.id == id) else {
            return Vec::new();
        };
        let key = id.to_string();
        let options: HashMap<_, _> = property.kind.options().into_iter().collect();
        let mut positions = HashMap::new();
        let mut groups = Vec::new();
        for row in rows {
            let raw = row.values.get(&key);
            let group = match &property.kind {
                PropertyKind::Text => raw
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                _ => board::row_groups(&property.kind, raw).pop().flatten(),
            };
            let index = *positions.entry(group.clone()).or_insert_with(|| {
                let label = match &property.kind {
                    PropertyKind::Text => group,
                    _ => {
                        group.and_then(|id| options.get(id.as_str()).map(|name| (*name).to_owned()))
                    }
                };
                groups.push((label, 0.0, 0usize));
                groups.len() - 1
            });
            if let Some(number) = value(row) {
                groups[index].1 += number;
                groups[index].2 += 1;
            }
        }
        groups
            .into_iter()
            .filter_map(|(label, sum, count)| {
                if count == 0 {
                    return None;
                }
                let number = if metric.is_some() && self.aggregate == Aggregate::Average {
                    sum / count as f64
                } else {
                    sum
                };
                number.is_finite().then_some((label, number))
            })
            .collect()
    }
}

fn fits(
    config: &ViewConfig,
    properties: &[Property],
    id: Id,
    test: fn(&PropertyKind) -> bool,
) -> bool {
    !config
        .columns
        .iter()
        .any(|c| c.property_id == id && c.hidden)
        && properties.iter().any(|p| p.id == id && test(&p.kind))
}

pub(crate) fn check(
    config: &ViewConfig,
    kind: ViewType,
    properties: &[Property],
) -> Result<(), String> {
    if let Some(chart) = config.chart {
        if kind != ViewType::Chart {
            return Err("config.chart".into());
        }
        if chart
            .metric
            .is_some_and(|id| !fits(config, properties, id, numeric))
        {
            return Err("config.chart.metric".into());
        }
        if chart
            .group_by
            .is_some_and(|id| !fits(config, properties, id, groupable))
        {
            return Err("config.chart.group_by".into());
        }
    }
    Ok(())
}

pub(crate) fn repair(config: &mut ViewConfig, kind: ViewType, properties: &[Property]) {
    if kind != ViewType::Chart {
        config.chart = None;
        return;
    }
    let mut chart = config.chart.unwrap_or_else(|| ChartConfig {
        metric: properties
            .iter()
            .find(|p| fits(config, properties, p.id, numeric))
            .map(|p| p.id),
        ..ChartConfig::default()
    });
    chart.metric = chart
        .metric
        .filter(|id| fits(config, properties, *id, numeric));
    chart.group_by = chart
        .group_by
        .filter(|id| fits(config, properties, *id, groupable));
    config.chart = Some(chart);
}
