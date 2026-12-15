//! The computed-value layer: values derived each time a database is read and never stored.
//!
//! The app reads the rows with their stored values, puts each relation cell's visible link ids
//! into `row.values` (and the linked rows into [`ComputeInput::related_pages`]), then calls
//! [`compute`]. Passes run in a fixed order, and a pass sees the results of the earlier ones:
//!
//! 1. rollups, over the target rows in [`ComputeInput::targets`]. For a rollup over a rollup or
//!    a formula, compute the target rows first;
//! 2. formulas, which read every value of the row, relations and rollups included.
//!
//! A computed value that fails (a formula's runtime error) is written as the type's error
//! shape, never as an error of the read: one bad cell must not fail the whole read.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::formula::{self, FillScope, Member};
use crate::rollups::{self, RollupTarget};
use crate::{DatabaseRow, Id, Property, PropertyKind};

/// A row that a relation cell of the read links to, and the reader can read.
#[derive(Clone, Debug, Serialize)]
pub struct RelatedPage {
    pub title: String,
    pub icon: Option<String>,
    /// The database the row belongs to (`Id::nil()` for a reference's target, which is no
    /// row).
    pub database_id: Id,
    /// A reference's target: the app's own key for it (`ENG-12`), shown before the title.
    pub key: Option<String>,
    /// A reference's target: where it opens (a relation's row opens through the view).
    pub href: Option<String>,
}

/// What [`compute`] reads besides the rows.
pub struct ComputeInput<'a> {
    /// The reader's IANA zone (`Europe/Berlin`), for date functions such as `today()`; an
    /// unknown zone reads as UTC.
    pub tz: &'a str,
    /// The people that person values, `name()` and `email()` resolve, by id.
    pub people: &'a HashMap<Id, Member>,
    /// Every row the relation cells link to, by row id.
    pub related_pages: &'a BTreeMap<String, RelatedPage>,
    /// The target database of each relation that a rollup reads, by database id. A rollup whose
    /// target is missing stays empty.
    pub targets: &'a HashMap<Id, RollupTarget<'a>>,
}

/// Kinds that have no stored value: computed on read, or (relation) stored as links.
#[must_use]
pub fn is_computed(kind: &PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Relation(_) | PropertyKind::Rollup(_) | PropertyKind::Formula(_)
    )
}

/// Puts every rollup and formula value into `row.values`, in the same JSON shape as a stored
/// value of its type.
pub fn compute(properties: &[Property], rows: &mut [DatabaseRow], input: &ComputeInput<'_>) {
    rollups::fill(properties, rows, input.targets, input.people);
    formula::fill(
        properties,
        rows,
        &FillScope {
            tz: input.tz,
            people: input.people,
            pages: input.related_pages,
        },
    );
}
