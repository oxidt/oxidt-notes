//! A database read with its relations and rollups, after the app loaded what it needs: the
//! database's rows with their link ids, the target databases of its relations (only the rows
//! linked to), and those targets' own targets one level further for a rollup over a rollup.
//! [`compute_read`] then computes from the deepest level up, each level complete (rollups and
//! formulas) before the level above reads it.
//!
//! Depth: a rollup reads its targets' values, rollups included, and those rollups read their
//! own targets' stored values and formulas. A rollup one level further down (a rollup of a
//! rollup of a rollup) reads as empty.
//!
//! The order of loading, for an app:
//! 1. the database (`main`), with every relation cell's link ids in `row.values`;
//! 2. for each id in [`targets_of`]`(main)` that the reader may see: that database with the
//!    rows [`linked_ids`] names (its own relation cells filled the same way);
//! 3. for each id in `targets_of` those: that database with the rows `linked_ids` of the
//!    second level names.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::computed::{ComputeInput, RelatedPage, compute};
use crate::formula::Member;
use crate::rollups::RollupTarget;
use crate::{DatabaseRow, Id, Property, PropertyKind};

/// One database as loaded: its properties and rows, relation cells holding link ids.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    pub properties: Vec<Property>,
    pub rows: Vec<DatabaseRow>,
}

/// The databases `properties`' relations point to.
#[must_use]
pub fn targets_of(properties: &[Property]) -> HashSet<Id> {
    properties
        .iter()
        .filter_map(|property| match &property.kind {
            PropertyKind::Relation(config) => Some(config.database_id),
            _ => None,
        })
        .collect()
}

/// The ids in `rows`' cells of `properties` for which `wanted` holds.
fn cell_ids<'a>(
    properties: &'a [Property],
    rows: &'a [DatabaseRow],
    wanted: impl Fn(&PropertyKind) -> bool + 'a,
) -> impl Iterator<Item = Id> + 'a {
    properties
        .iter()
        .filter(move |p| wanted(&p.kind))
        .flat_map(move |p| {
            rows.iter()
                .filter_map(move |row| row.values.get(&p.id.to_string()))
                .filter_map(serde_json::Value::as_array)
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .filter_map(|id| id.parse().ok())
        })
}

/// The ids `rows` link to through `properties`' relations into `target`.
#[must_use]
pub fn linked_ids(properties: &[Property], rows: &[DatabaseRow], target: Id) -> HashSet<Id> {
    cell_ids(
        properties,
        rows,
        move |kind| matches!(kind, PropertyKind::Relation(c) if c.database_id == target),
    )
    .collect()
}

/// The ids `rows` name in their references to `target` (what the app resolves, such as
/// `"issue"`), in no particular order and without repeats.
#[must_use]
pub fn reference_ids(properties: &[Property], rows: &[DatabaseRow], target: &str) -> Vec<Id> {
    let ids: HashSet<Id> = cell_ids(
        properties,
        rows,
        move |kind| matches!(kind, PropertyKind::Reference(c) if c.target == target),
    )
    .collect();
    ids.into_iter().collect()
}

/// Every loaded row as a relation's target, by row id. The app adds its reference targets.
#[must_use]
pub fn related_rows(loaded: &HashMap<Id, Loaded>) -> BTreeMap<String, RelatedPage> {
    loaded
        .iter()
        .flat_map(|(id, loaded)| {
            loaded.rows.iter().map(move |row| {
                let page = RelatedPage {
                    title: row.title.clone(),
                    icon: row.icon.clone(),
                    database_id: *id,
                    key: None,
                    href: None,
                };
                (row.id.to_string(), page)
            })
        })
        .collect()
}

/// What [`compute_read`] reads besides the database.
pub struct Levels<'a> {
    /// Every loaded database (the targets and their targets), by id.
    pub loaded: &'a HashMap<Id, Loaded>,
    /// The main database's targets that were loaded.
    pub first: &'a HashSet<Id>,
    /// The first level's targets that were loaded.
    pub second: &'a HashSet<Id>,
    pub related_pages: &'a BTreeMap<String, RelatedPage>,
    pub people: &'a HashMap<Id, Member>,
    /// The reader's IANA zone.
    pub tz: &'a str,
}

fn by_id(rows: &[DatabaseRow]) -> HashMap<String, DatabaseRow> {
    rows.iter()
        .map(|row| (row.id.to_string(), row.clone()))
        .collect()
}

fn compute_with(
    properties: &[Property],
    rows: &mut [DatabaseRow],
    targets: &HashMap<Id, (Loaded, HashMap<String, DatabaseRow>)>,
    levels: &Levels<'_>,
) {
    let targets: HashMap<Id, RollupTarget<'_>> = targets
        .iter()
        .map(|(id, (loaded, rows))| {
            let target = RollupTarget {
                properties: &loaded.properties,
                rows,
                related_pages: levels.related_pages,
            };
            (*id, target)
        })
        .collect();
    compute(
        properties,
        rows,
        &ComputeInput {
            tz: levels.tz,
            people: levels.people,
            related_pages: levels.related_pages,
            targets: &targets,
        },
    );
}

/// Puts every rollup and formula value into `rows` (of a database with `properties`), each
/// level fully computed before the level above reads it: the targets' targets get their
/// formulas (their own rollups would need a third level, which is not read, so they stay
/// empty); then the targets, against them; then `rows`. A target that is not loaded reads as
/// empty: its rollups stay empty.
pub fn compute_read(properties: &[Property], rows: &mut [DatabaseRow], levels: &Levels<'_>) {
    let none = HashMap::new();
    let raw: HashMap<Id, (Loaded, HashMap<String, DatabaseRow>)> = levels
        .loaded
        .iter()
        .filter(|(id, _)| levels.second.contains(id))
        .map(|(id, loaded)| {
            let mut loaded = loaded.clone();
            compute_with(&loaded.properties, &mut loaded.rows, &none, levels);
            let rows = by_id(&loaded.rows);
            (*id, (loaded, rows))
        })
        .collect();
    let mut level = HashMap::new();
    for target in levels.first {
        let Some(loaded) = levels.loaded.get(target) else {
            continue;
        };
        let mut loaded = loaded.clone();
        compute_with(&loaded.properties, &mut loaded.rows, &raw, levels);
        let rows = by_id(&loaded.rows);
        level.insert(*target, (loaded, rows));
    }
    compute_with(properties, rows, &level, levels);
}
