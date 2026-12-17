//! A database read with its relations and rollups: loads what `oxidt_notes_core::levels`
//! computes (the rows with their links, the target databases of its relations, each loaded
//! once, and their own targets one level further), plus the pages its references name and the
//! pickers' first pages.

use std::collections::{BTreeMap, HashMap, HashSet};

use oxidt_notes_core::levels::{self, Levels, Loaded, linked_ids, targets_of};
use oxidt_notes_core::{DatabaseRow, Id, Property, PropertyKind, RelatedPage};
use sqlx::PgPool;

use crate::store::{self, Result};

/// What a database page needs: its rows computed, every row a relation links to, and the
/// rows of each target database for the relation pickers.
pub struct Read {
    pub properties: Vec<Property>,
    pub rows: Vec<DatabaseRow>,
    pub related_pages: BTreeMap<String, RelatedPage>,
    /// The rows of each relation's target database as `(id, title)`, by database id.
    pub link_options: HashMap<Id, Vec<(Id, String)>>,
}

/// A target database as a read needs it: its properties and only the rows `ids` names (what
/// the rows above link to), with their own links.
async fn load_linked(pool: &PgPool, database: Id, ids: &HashSet<Id>) -> Result<Loaded> {
    let properties = store::properties(pool, database).await?;
    let ids: Vec<Id> = ids.iter().copied().collect();
    let mut rows = store::rows_by_ids(pool, database, &ids).await?;
    store::fill_relations(pool, &properties, &mut rows).await?;
    Ok(Loaded { properties, rows })
}

/// How many choices a picker gets in the page; more come from the app's search route.
pub const FIRST_CHOICES: i64 = 20;

async fn load(pool: &PgPool, database: Id) -> Result<Loaded> {
    let properties = store::properties(pool, database).await?;
    let mut rows = store::rows(pool, database).await?;
    store::fill_relations(pool, &properties, &mut rows).await?;
    Ok(Loaded { properties, rows })
}

/// Reads `database` with everything its relations and rollups need. A target that was
/// deleted reads as empty: its links are gone and its rollups stay empty. `page_href` is where
/// the app opens a page.
pub async fn read(pool: &PgPool, database: Id, page_href: fn(Id) -> String) -> Result<Read> {
    read_finding(pool, database, None, page_href).await
}

/// [`read`], with the pickers of the property `find` showing what matches its text.
pub async fn read_finding(
    pool: &PgPool,
    database: Id,
    find: Option<(Id, &str)>,
    page_href: fn(Id) -> String,
) -> Result<Read> {
    let main = load(pool, database).await?;
    // Every database loaded once: the targets, and the targets' targets.
    let mut loaded: HashMap<Id, Loaded> = HashMap::from([(database, main.clone())]);
    // A relation whose target database was deleted has nothing to read or link to.
    let mut first: HashSet<Id> = HashSet::new();
    for target in targets_of(&main.properties) {
        if store::database(pool, target).await?.is_some() {
            first.insert(target);
        }
    }
    // Only the rows the read links to, not the targets' whole databases.
    let mut second = HashSet::new();
    for target in &first {
        if !loaded.contains_key(target) {
            let ids = linked_ids(&main.properties, &main.rows, *target);
            loaded.insert(*target, load_linked(pool, *target, &ids).await?);
        }
        second.extend(targets_of(&loaded[target].properties));
    }
    for target in &second {
        if !loaded.contains_key(target) {
            let ids: HashSet<Id> = first
                .iter()
                .flat_map(|db| linked_ids(&loaded[db].properties, &loaded[db].rows, *target))
                .collect();
            loaded.insert(*target, load_linked(pool, *target, &ids).await?);
        }
    }
    let mut related_pages = levels::related_rows(&loaded);
    // References point at pages: the ones the rows name and are not in the trash
    // are targets (one in the trash reads as missing); the picker gets a first page.
    let references: Vec<Id> = main
        .properties
        .iter()
        .filter(|p| matches!(&p.kind, PropertyKind::Reference(c) if c.target == "page"))
        .map(|p| p.id)
        .collect();
    let named = levels::reference_ids(&main.properties, &main.rows, "page");
    for (id, title) in crate::page_links::pages_by_ids(pool, &named).await? {
        related_pages.insert(
            id.to_string(),
            RelatedPage {
                title,
                icon: None,
                database_id: Id::nil(),
                key: None,
                href: Some(page_href(id)),
            },
        );
    }
    let mut rows = main.rows;
    let people = HashMap::new();
    levels::compute_read(
        &main.properties,
        &mut rows,
        &Levels {
            loaded: &loaded,
            first: &first,
            second: &second,
            related_pages: &related_pages,
            people: &people,
            tz: "UTC",
        },
    );
    // A first page of each target's rows for the pickers (`find`: one relation's target
    // searched, for a page without script); the rest come from the search route.
    let mut link_options: HashMap<Id, Vec<(Id, String)>> = HashMap::new();
    for target in &first {
        let query = find
            .filter(|(property, _)| {
                main.properties.iter().any(|p| {
                    p.id == *property
                        && matches!(&p.kind, PropertyKind::Relation(c) if c.database_id == *target)
                })
            })
            .map_or("", |(_, query)| query);
        link_options.insert(
            *target,
            store::row_choices(pool, *target, query, FIRST_CHOICES).await?,
        );
    }
    for property in references {
        let query = find
            .filter(|(found, _)| *found == property)
            .map_or("", |(_, query)| query);
        link_options.insert(
            property,
            crate::page_links::page_choices(pool, query, FIRST_CHOICES).await?,
        );
    }
    Ok(Read {
        properties: main.properties,
        rows,
        related_pages,
        link_options,
    })
}
