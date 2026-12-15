//! Editing a property after it was made: a number's format, the options of a select,
//! multi-select or status, a change of type, and what a deletion takes with it.
//!
//! - [`number_config`] reads the number fields of an edit form;
//! - [`edit_options`] renames, recolours, adds, deletes, moves and regroups options; a status
//!   keeps at least one "to do" option. [`without_option`] is what a value becomes when its
//!   option goes, and [`Usage`] counts the values and option uses a confirmation names;
//! - [`type_changes`] lists the types a property can change to, and [`Conversion::counts`]
//!   what a change would convert and clear (run `convert` first, as a dry run);
//! - [`dependents`] lists what reads a property (rollups, the other side of its pair,
//!   formulas, board groupings), for the delete confirmation.

use std::collections::HashMap;

use serde_json::Value;

use crate::model::select_options;
use crate::{
    Conversion, DatabaseRow, DatabaseView, Id, MAX_NAME_CHARS, MAX_OPTIONS, NumberConfig,
    NumberFormat, OptionColor, Property, PropertyKind, PropertyType, RelationConfig, RelationLimit,
    StatusGroup, StatusOption, numbers,
};

/// The number fields of an edit form as a config: `format` (a `NumberFormat` name),
/// `currency` (a code from `numbers::CURRENCIES`, or `other` with the code in `other`),
/// `unit` (plain formats only; ignored for the others) and `decimals` (empty, or 0 to 6).
/// The error is a sentence for people.
pub fn number_config(
    format: &str,
    currency: &str,
    other: &str,
    unit: &str,
    decimals: &str,
) -> Result<NumberConfig, String> {
    let format: NumberFormat = serde_json::from_value(Value::String(format.trim().to_owned()))
        .map_err(|_| "Pick a number format.".to_owned())?;
    let currency = match format {
        NumberFormat::Currency => {
            let code = if currency.trim() == "other" {
                other.trim().to_ascii_uppercase()
            } else {
                currency.trim().to_owned()
            };
            if code.len() != 3 || !code.bytes().all(|byte| byte.is_ascii_uppercase()) {
                return Err("Pick a currency, or type its three-letter code, like SEK.".to_owned());
            }
            Some(code)
        }
        _ => None,
    };
    let unit = unit.trim();
    let unit = match format {
        NumberFormat::Number | NumberFormat::NumberWithCommas if !unit.is_empty() => {
            if !numbers::valid_unit(unit) {
                return Err(format!(
                    "A unit has up to {} characters and does not start with a digit, like h or kg.",
                    numbers::MAX_UNIT_CHARS
                ));
            }
            Some(unit.to_owned())
        }
        _ => None,
    };
    let decimals = match decimals.trim() {
        "" => None,
        text => Some(
            text.parse::<u8>()
                .ok()
                .filter(|places| *places <= numbers::MAX_DECIMALS)
                .ok_or_else(|| format!("Pick 0 to {} decimal places.", numbers::MAX_DECIMALS))?,
        ),
    };
    let config = NumberConfig {
        format,
        currency,
        unit,
        decimals,
    };
    numbers::check(&config)?;
    Ok(config)
}

/// One change to the options of a select, multi-select or status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionEdit {
    Rename {
        id: String,
        name: String,
    },
    Recolor {
        id: String,
        color: OptionColor,
    },
    /// A new option at the end (of its group, for a status).
    Add {
        name: String,
        group: Option<StatusGroup>,
    },
    /// Values using it are cleared: see [`without_option`].
    Delete {
        id: String,
    },
    /// One place up or down.
    Move {
        id: String,
        up: bool,
    },
    Regroup {
        id: String,
        group: StatusGroup,
    },
}

/// The colours new options get, in turn.
const NEW_COLORS: [OptionColor; 9] = [
    OptionColor::Blue,
    OptionColor::Green,
    OptionColor::Orange,
    OptionColor::Purple,
    OptionColor::Red,
    OptionColor::Yellow,
    OptionColor::Pink,
    OptionColor::Brown,
    OptionColor::Gray,
];

/// `kind` with one option change applied. Names are trimmed, 1 to 200 characters and unique
/// (ignoring case); a property has at most 200 options; a status keeps at least one "to do"
/// option. The error is a sentence for people.
pub fn edit_options(kind: &PropertyKind, edit: OptionEdit) -> Result<PropertyKind, String> {
    let status = matches!(kind, PropertyKind::Status(_));
    let mut options: Vec<StatusOption> = match kind {
        PropertyKind::Select(list) | PropertyKind::MultiSelect(list) => list
            .iter()
            .map(|option| StatusOption {
                id: option.id.clone(),
                name: option.name.clone(),
                color: option.color,
                group: StatusGroup::Todo,
            })
            .collect(),
        PropertyKind::Status(list) => list.clone(),
        _ => return Err("This property has no options.".to_owned()),
    };
    let find = |options: &[StatusOption], id: &str| {
        options
            .iter()
            .position(|option| option.id == id)
            .ok_or_else(|| "That option no longer exists.".to_owned())
    };
    let named = |options: &[StatusOption], name: &str, except: Option<usize>| {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Err(format!(
                "An option needs a name of up to {MAX_NAME_CHARS} characters."
            ));
        }
        if options
            .iter()
            .enumerate()
            .any(|(at, option)| Some(at) != except && option.name.eq_ignore_ascii_case(name))
        {
            return Err(format!("There is already an option named \"{name}\"."));
        }
        Ok(name.to_owned())
    };
    match edit {
        OptionEdit::Rename { id, name } => {
            let at = find(&options, &id)?;
            options[at].name = named(&options, &name, Some(at))?;
        }
        OptionEdit::Recolor { id, color } => {
            let at = find(&options, &id)?;
            options[at].color = color;
        }
        OptionEdit::Add { name, group } => {
            if options.len() >= MAX_OPTIONS {
                return Err(format!("A property has room for {MAX_OPTIONS} options."));
            }
            let name = named(&options, &name, None)?;
            let group = if status {
                group.unwrap_or_default()
            } else {
                StatusGroup::Todo
            };
            let option = StatusOption {
                id: Id::now_v7().to_string(),
                name,
                color: NEW_COLORS[options.len() % NEW_COLORS.len()],
                group,
            };
            // A status lists its options by group: the new one goes last in its group.
            let at = if status {
                options
                    .iter()
                    .rposition(|other| other.group == group)
                    .map_or(options.len(), |at| at + 1)
            } else {
                options.len()
            };
            options.insert(at, option);
        }
        OptionEdit::Delete { id } => {
            let at = find(&options, &id)?;
            options.remove(at);
        }
        OptionEdit::Move { id, up } => {
            let at = find(&options, &id)?;
            // A status moves within its group.
            let next = if up {
                (0..at)
                    .rev()
                    .find(|other| !status || options[*other].group == options[at].group)
            } else {
                (at + 1..options.len())
                    .find(|other| !status || options[*other].group == options[at].group)
            };
            if let Some(next) = next {
                options.swap(at, next);
            }
        }
        OptionEdit::Regroup { id, group } => {
            if !status {
                return Err("Only a status has groups.".to_owned());
            }
            let at = find(&options, &id)?;
            let mut option = options.remove(at);
            option.group = group;
            let at = options
                .iter()
                .rposition(|other| other.group == group)
                .map_or_else(
                    || {
                        // The first of its group: after the groups before it.
                        options
                            .iter()
                            .position(|other| rank(other.group) > rank(group))
                            .unwrap_or(options.len())
                    },
                    |at| at + 1,
                );
            options.insert(at, option);
        }
    }
    if status
        && !options
            .iter()
            .any(|option| option.group == StatusGroup::Todo)
    {
        return Err("A status keeps at least one To-do option.".to_owned());
    }
    Ok(match kind {
        PropertyKind::Select(_) => PropertyKind::Select(select_options(options)),
        PropertyKind::MultiSelect(_) => PropertyKind::MultiSelect(select_options(options)),
        _ => PropertyKind::Status(options),
    })
}

const fn rank(group: StatusGroup) -> u8 {
    match group {
        StatusGroup::Todo => 0,
        StatusGroup::InProgress => 1,
        StatusGroup::Done => 2,
    }
}

/// Whether a stored value of an option property uses option `id`.
#[must_use]
pub fn uses_option(raw: &Value, id: &str) -> bool {
    match raw {
        Value::String(one) => one == id,
        Value::Array(many) => many.iter().any(|item| item == id),
        _ => false,
    }
}

/// What a stored value becomes when option `id` goes: `None` when it does not use it,
/// `Some(None)` when it is cleared (a select's or status's, or a multi-select's last option),
/// `Some(Some(rest))` for a multi-select's other options.
#[must_use]
pub fn without_option(raw: &Value, id: &str) -> Option<Option<Value>> {
    if !uses_option(raw, id) {
        return None;
    }
    Some(match raw {
        Value::Array(many) => {
            let rest: Vec<Value> = many.iter().filter(|item| *item != id).cloned().collect();
            (!rest.is_empty()).then_some(Value::Array(rest))
        }
        _ => None,
    })
}

/// How many rows hold a value for each property, and how many use each option, over all rows
/// of a database (not one view's), for the counts a confirmation names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    values: HashMap<Id, usize>,
    options: HashMap<(Id, String), usize>,
}

impl Usage {
    #[must_use]
    pub fn of(properties: &[Property], rows: &[DatabaseRow]) -> Self {
        let mut usage = Self::default();
        for property in properties {
            let key = property.id.to_string();
            let options = property.kind.options();
            for row in rows {
                let Some(value) = row.values.get(&key).filter(|value| !value.is_null()) else {
                    continue;
                };
                *usage.values.entry(property.id).or_default() += 1;
                for (id, _) in &options {
                    if uses_option(value, id) {
                        *usage
                            .options
                            .entry((property.id, (*id).to_owned()))
                            .or_default() += 1;
                    }
                }
            }
        }
        usage
    }

    /// Rows with a value for `property`.
    #[must_use]
    pub fn values(&self, property: Id) -> usize {
        self.values.get(&property).copied().unwrap_or_default()
    }

    /// Rows whose value uses option `id` of `property`.
    #[must_use]
    pub fn option(&self, property: Id, id: &str) -> usize {
        self.options
            .get(&(property, id.to_owned()))
            .copied()
            .unwrap_or_default()
    }
}

/// The types whose values are typed in a cell; a property of one can change to another.
const CHANGEABLE: [PropertyType; 10] = [
    PropertyType::Text,
    PropertyType::Number,
    PropertyType::Select,
    PropertyType::MultiSelect,
    PropertyType::Status,
    PropertyType::Date,
    PropertyType::Checkbox,
    PropertyType::Url,
    PropertyType::Email,
    PropertyType::Phone,
];

/// The types a property of `kind` can change to, through [`crate::convert`]: between the types
/// typed in a cell. The title, relations, rollups, formulas and the other computed types do
/// not change type (their values are not stored, or not convertible).
#[must_use]
pub fn type_changes(kind: &PropertyKind) -> Vec<PropertyType> {
    let own = kind.property_type();
    if !CHANGEABLE.contains(&own) {
        return Vec::new();
    }
    CHANGEABLE
        .into_iter()
        .filter(|other| *other != own)
        .collect()
}

impl Conversion {
    /// A dry run's counts: `(converted, cleared)` among the values passed to `convert`.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        let converted = self
            .values
            .iter()
            .filter(|(_, value)| value.is_some())
            .count();
        (converted, self.values.len() - converted)
    }
}

/// A relation's limit, changed: `most` is the most rows one cell links to now. Changing to
/// "one row at most" while a cell links more is refused rather than dropping links. Only the
/// side that holds the pair's limit (a one-way relation or a pair's primary) changes it.
pub fn limit_change(
    config: &RelationConfig,
    limit: RelationLimit,
    most: usize,
) -> Result<RelationConfig, String> {
    if !config.primary {
        return Err("Its limit is set on the other side of the pair.".to_owned());
    }
    if limit == RelationLimit::One && most > 1 {
        return Err(format!(
            "A row links {most} rows. Unlink all but one in each row first."
        ));
    }
    Ok(RelationConfig {
        limit,
        ..config.clone()
    })
}

/// Something that reads a property, named in its delete confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dependent {
    /// A rollup reads it, through it (a relation) or from it (a target).
    Rollup { name: String, database: Id },
    /// The other side of its two-way relation, which stays as a one-way relation.
    Pair { name: String, database: Id },
    /// A formula of the same database reads it.
    Formula { name: String },
    /// A view groups its board by it, or its lanes.
    Grouping { view: String },
    /// A chart plots this property or groups by it.
    Chart { view: String, metric: bool },
}

/// What reads `property` of `database`: rollups in any database (`all`, every database's
/// properties by id), the other side of its pair, formulas of the same database and the
/// views (`views`, the database's) that group by it.
#[must_use]
pub fn dependents(
    property: &Property,
    database: Id,
    all: &HashMap<Id, Vec<Property>>,
    views: &[DatabaseView],
) -> Vec<Dependent> {
    let mut found = Vec::new();
    let own = all.get(&database).map(Vec::as_slice).unwrap_or_default();
    // Relations anywhere that link to this database, for rollups that read this property.
    for (other, properties) in all {
        for rollup in properties {
            let PropertyKind::Rollup(config) = &rollup.kind else {
                continue;
            };
            let through = *other == database && config.relation_property_id == property.id;
            let reads = config.target_property_id == property.id
                && properties.iter().any(|relation| {
                    relation.id == config.relation_property_id
                        && matches!(&relation.kind, PropertyKind::Relation(r) if r.database_id == database)
                });
            if (through || reads) && rollup.id != property.id {
                found.push(Dependent::Rollup {
                    name: rollup.name.clone(),
                    database: *other,
                });
            }
        }
    }
    if let PropertyKind::Relation(config) = &property.kind
        && let Some(other) = config.synced_property_id
        && let Some(pair) = all
            .get(&config.database_id)
            .and_then(|properties| properties.iter().find(|p| p.id == other))
    {
        found.push(Dependent::Pair {
            name: pair.name.clone(),
            database: config.database_id,
        });
    }
    let quoted = format!("\"{}\"", property.id);
    for formula in own {
        if let PropertyKind::Formula(config) = &formula.kind
            && formula.id != property.id
            && config.expression.contains(&quoted)
        {
            found.push(Dependent::Formula {
                name: formula.name.clone(),
            });
        }
    }
    for view in views {
        if let Some(chart) = view.config.chart
            && (chart.metric == Some(property.id) || chart.group_by == Some(property.id))
        {
            found.push(Dependent::Chart {
                view: view.name.clone(),
                metric: chart.metric == Some(property.id),
            });
        }
        if view.config.group_by == Some(property.id)
            || view.config.sub_group_by == Some(property.id)
        {
            found.push(Dependent::Grouping {
                view: view.name.clone(),
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{ViewConfig, ViewType, convert, parse_value};

    fn status() -> PropertyKind {
        PropertyKind::parse(
            PropertyType::Status,
            Some(&json!({ "options": [
                { "id": "todo", "name": "Not started", "group": "todo" },
                { "id": "doing", "name": "Doing", "group": "in_progress" },
                { "id": "done", "name": "Done", "group": "done" },
            ]})),
        )
        .unwrap()
    }

    fn select() -> PropertyKind {
        PropertyKind::parse(
            PropertyType::Select,
            Some(&json!({ "options": [
                { "id": "low", "name": "Low", "color": "gray" },
                { "id": "high", "name": "High", "color": "red" },
            ]})),
        )
        .unwrap()
    }

    fn names(kind: &PropertyKind) -> Vec<&str> {
        kind.options().into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn number_fields_become_a_config() {
        let hours = number_config("number", "", "", " h ", "1").unwrap();
        assert_eq!(hours.unit.as_deref(), Some("h"));
        assert_eq!(hours.decimals, Some(1));
        let yen = number_config("currency", "JPY", "", "kg", "").unwrap();
        assert_eq!(yen.currency.as_deref(), Some("JPY"));
        assert_eq!(yen.unit, None, "a unit is ignored for a currency");
        let sek = number_config("currency", "other", " sek ", "", "").unwrap();
        assert_eq!(sek.currency.as_deref(), Some("SEK"));
        assert!(number_config("currency", "other", "kronor", "", "").is_err());
        assert!(number_config("number", "", "", "", "7").is_err());
        assert!(number_config("number", "", "", "<b>", "").is_err());
        assert!(number_config("roman", "", "", "", "").is_err());
        let percent = number_config("percent", "", "", "h", "").unwrap();
        assert_eq!(percent.unit, None);
        // Stored configs from before units still parse.
        let old = json!({ "format": "currency", "currency": "EUR" });
        assert!(PropertyKind::parse(PropertyType::Number, Some(&old)).is_ok());
        let with = json!({ "format": "number", "unit": "h", "decimals": 1 });
        assert!(PropertyKind::parse(PropertyType::Number, Some(&with)).is_ok());
        let bad = json!({ "format": "percent", "unit": "h" });
        assert_eq!(
            PropertyKind::parse(PropertyType::Number, Some(&bad)),
            Err("config.unit".to_owned())
        );
    }

    #[test]
    fn options_are_renamed_recoloured_added_moved_and_deleted() {
        let kind = select();
        let kind = edit_options(
            &kind,
            OptionEdit::Rename {
                id: "low".into(),
                name: " Lowest ".into(),
            },
        )
        .unwrap();
        assert_eq!(names(&kind), ["Lowest", "High"]);
        assert!(
            edit_options(
                &kind,
                OptionEdit::Rename {
                    id: "low".into(),
                    name: "high".into()
                }
            )
            .is_err()
        );
        let kind = edit_options(
            &kind,
            OptionEdit::Recolor {
                id: "high".into(),
                color: OptionColor::Green,
            },
        )
        .unwrap();
        let PropertyKind::Select(options) = &kind else {
            panic!()
        };
        assert_eq!(options[1].color, OptionColor::Green);
        let kind = edit_options(
            &kind,
            OptionEdit::Add {
                name: "Medium".into(),
                group: None,
            },
        )
        .unwrap();
        assert_eq!(names(&kind), ["Lowest", "High", "Medium"]);
        let medium = kind.options()[2].0.to_owned();
        let kind = edit_options(
            &kind,
            OptionEdit::Move {
                id: medium.clone(),
                up: true,
            },
        )
        .unwrap();
        assert_eq!(names(&kind), ["Lowest", "Medium", "High"]);
        let kind = edit_options(&kind, OptionEdit::Delete { id: "low".into() }).unwrap();
        assert_eq!(names(&kind), ["Medium", "High"]);
        assert!(edit_options(&kind, OptionEdit::Delete { id: "low".into() }).is_err());
    }

    #[test]
    fn a_status_keeps_a_to_do_option_and_its_groups_in_order() {
        let kind = status();
        assert_eq!(
            edit_options(&kind, OptionEdit::Delete { id: "todo".into() }),
            Err("A status keeps at least one To-do option.".to_owned())
        );
        assert!(
            edit_options(
                &kind,
                OptionEdit::Regroup {
                    id: "todo".into(),
                    group: StatusGroup::Done
                }
            )
            .is_err()
        );
        let kind = edit_options(
            &kind,
            OptionEdit::Add {
                name: "Backlog".into(),
                group: Some(StatusGroup::Todo),
            },
        )
        .unwrap();
        assert_eq!(names(&kind), ["Not started", "Backlog", "Doing", "Done"]);
        let kind = edit_options(
            &kind,
            OptionEdit::Regroup {
                id: "doing".into(),
                group: StatusGroup::Done,
            },
        )
        .unwrap();
        assert_eq!(names(&kind), ["Not started", "Backlog", "Done", "Doing"]);
        // Moving stays within the group.
        let kind = edit_options(
            &kind,
            OptionEdit::Move {
                id: "done".into(),
                up: true,
            },
        )
        .unwrap();
        assert_eq!(names(&kind), ["Not started", "Backlog", "Done", "Doing"]);
        let doing = edit_options(
            &kind,
            OptionEdit::Move {
                id: "doing".into(),
                up: true,
            },
        )
        .unwrap();
        assert_eq!(names(&doing), ["Not started", "Backlog", "Doing", "Done"]);
        // Now the original to-do may go: Backlog is one too.
        assert!(edit_options(&kind, OptionEdit::Delete { id: "todo".into() }).is_ok());
    }

    #[test]
    fn values_lose_a_deleted_option() {
        assert_eq!(without_option(&json!("high"), "low"), None);
        assert_eq!(without_option(&json!("high"), "high"), Some(None));
        assert_eq!(
            without_option(&json!(["a", "b"]), "a"),
            Some(Some(json!(["b"])))
        );
        assert_eq!(without_option(&json!(["a"]), "a"), Some(None));
    }

    #[test]
    fn a_type_change_is_counted_before_it_is_applied() {
        assert!(type_changes(&PropertyKind::Title).is_empty());
        let text_changes = type_changes(&PropertyKind::Text);
        assert!(text_changes.contains(&PropertyType::Number));
        assert!(!text_changes.contains(&PropertyType::Text));
        assert!(!text_changes.contains(&PropertyType::Formula));
        let values = vec![
            (
                "a".to_owned(),
                parse_value(&PropertyKind::Text, &json!("12"))
                    .unwrap()
                    .unwrap(),
            ),
            (
                "b".to_owned(),
                parse_value(&PropertyKind::Text, &json!("20,5"))
                    .unwrap()
                    .unwrap(),
            ),
            (
                "c".to_owned(),
                parse_value(&PropertyKind::Text, &json!("soon"))
                    .unwrap()
                    .unwrap(),
            ),
        ];
        let conversion = convert(&PropertyKind::Text, PropertyType::Number, values);
        assert_eq!(conversion.counts(), (2, 1));
        // A number becomes the text it shows.
        let percent =
            PropertyKind::parse(PropertyType::Number, Some(&json!({ "format": "percent" })))
                .unwrap();
        let conversion = convert(
            &percent,
            PropertyType::Text,
            vec![("a".to_owned(), crate::CellValue::Number(0.2))],
        );
        assert_eq!(
            conversion.values[0].1,
            Some(crate::CellValue::Text("20%".to_owned()))
        );
    }

    #[test]
    fn a_limit_of_one_is_refused_while_a_cell_links_more() {
        let config = RelationConfig {
            database_id: Id::now_v7(),
            limit: RelationLimit::None,
            synced_property_id: None,
            primary: true,
            two_way: None,
        };
        assert!(limit_change(&config, RelationLimit::One, 2).is_err());
        assert_eq!(
            limit_change(&config, RelationLimit::One, 1).unwrap().limit,
            RelationLimit::One
        );
        let synced = RelationConfig::synced(Id::now_v7(), Id::now_v7());
        assert!(limit_change(&synced, RelationLimit::One, 0).is_err());
    }

    #[test]
    fn dependents_name_rollups_pairs_formulas_and_groupings() {
        let (tasks, projects) = (Id::now_v7(), Id::now_v7());
        let property = |name: &str, kind: PropertyKind| Property {
            id: Id::now_v7(),
            name: name.to_owned(),
            kind,
            position: 0,
        };
        let hours = property("Hours", PropertyKind::Number(NumberConfig::default()));
        let status = property("Status", status());
        let back = property(
            "Tasks",
            PropertyKind::Relation(RelationConfig::synced(tasks, Id::now_v7())),
        );
        let project = property(
            "Project",
            PropertyKind::Relation(RelationConfig {
                database_id: projects,
                limit: RelationLimit::One,
                synced_property_id: Some(back.id),
                primary: true,
                two_way: None,
            }),
        );
        let double = property(
            "Double",
            PropertyKind::parse(
                PropertyType::Formula,
                Some(&json!({ "expression": format!("prop(\"{}\") * 2", hours.id) })),
            )
            .unwrap(),
        );
        let total = property(
            "Total",
            PropertyKind::Rollup(crate::RollupConfig {
                relation_property_id: back.id,
                target_property_id: hours.id,
                function: crate::RollupFunction::Sum,
            }),
        );
        let all = HashMap::from([
            (
                tasks,
                vec![hours.clone(), status.clone(), project.clone(), double],
            ),
            (projects, vec![back.clone(), total]),
        ]);
        let mut board = ViewConfig::for_view(ViewType::Board, &all[&tasks]);
        board.group_by = Some(status.id);
        let views = vec![DatabaseView {
            id: Id::now_v7(),
            name: "Board".to_owned(),
            view_type: ViewType::Board,
            config: board,
            position: 0,
        }];
        assert_eq!(
            dependents(&hours, tasks, &all, &views),
            [
                Dependent::Rollup {
                    name: "Total".to_owned(),
                    database: projects
                },
                Dependent::Formula {
                    name: "Double".to_owned()
                },
            ]
        );
        assert_eq!(
            dependents(&project, tasks, &all, &views),
            [Dependent::Pair {
                name: "Tasks".to_owned(),
                database: projects
            }]
        );
        assert_eq!(
            dependents(&status, tasks, &all, &views),
            [Dependent::Grouping {
                view: "Board".to_owned()
            }]
        );
    }
}
