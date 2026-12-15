//! Board grouping: the property whose groups are the columns, the optional property
//! whose groups are the lanes, and the group ids each of them has.

use std::collections::HashSet;

use serde_json::Value;

use crate::{
    CellValue, DatabaseRow, Id, MAX_OPTIONS, OptionColor, Property, PropertyKind, StatusGroup,
    ViewConfig, ViewType, parse_value,
};

/// A property whose groups can be a board's columns.
pub const fn groupable(kind: &PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Select(_)
            | PropertyKind::Status(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Person
    )
}

/// A property whose groups can be a board's lanes: a column property or a checkbox.
const fn laneable(kind: &PropertyKind) -> bool {
    groupable(kind) || matches!(kind, PropertyKind::Checkbox)
}

/// Whether `group` is a group of a property of `kind`: an option id or a user id, `null` for "no
/// value", and `"true"` or `"false"` for a checkbox (which has no empty group).
fn fits(kind: &PropertyKind, group: Option<&str>) -> bool {
    match (kind, group) {
        (PropertyKind::Checkbox, group) => matches!(group, Some("true" | "false")),
        (_, None) => true,
        (PropertyKind::Person, Some(id)) => id.parse::<Id>().is_ok(),
        (kind, Some(id)) => kind.has_option(id),
    }
}

/// Drops groups that are not groups of `kind`, and repeats.
fn retain_groups(groups: &mut Vec<Option<String>>, kind: Option<&PropertyKind>) {
    let mut seen = HashSet::new();
    groups.retain(|group| {
        kind.is_some_and(|kind| fits(kind, group.as_deref())) && seen.insert(group.clone())
    });
}

/// The property a board groups by when it names none: the first status, else the first select.
fn default_group_by(properties: &[Property]) -> Option<Id> {
    properties
        .iter()
        .find(|property| matches!(property.kind, PropertyKind::Status(_)))
        .or_else(|| {
            properties
                .iter()
                .find(|property| matches!(property.kind, PropertyKind::Select(_)))
        })
        .map(|property| property.id)
}

/// The board part of `ViewConfig::repair`. A board whose group property is gone or cannot group
/// groups by the default one, with the default order; a lane property that is gone, cannot group
/// lanes or is the group property is dropped with its order. Groups that are not groups of their
/// property go.
pub fn repair(config: &mut ViewConfig, view_type: ViewType, properties: &[Property]) {
    let kind = |id: Id| {
        properties
            .iter()
            .find(|property| property.id == id)
            .map(|property| &property.kind)
    };
    let group_by = config
        .group_by
        .filter(|id| kind(*id).is_some_and(groupable));
    let group_by = match view_type {
        ViewType::Board => group_by.or_else(|| default_group_by(properties)),
        _ => group_by,
    };
    if group_by != config.group_by {
        config.group_order.clear();
        config.hidden_groups.clear();
        config.group_by = group_by;
    }
    let sub_group_by = config
        .sub_group_by
        .filter(|id| Some(*id) != group_by && kind(*id).is_some_and(laneable));
    if sub_group_by != config.sub_group_by {
        config.sub_group_order.clear();
        config.hidden_sub_groups.clear();
        config.sub_group_by = sub_group_by;
    }
    let group_kind = group_by.and_then(kind);
    retain_groups(&mut config.group_order, group_kind);
    retain_groups(&mut config.hidden_groups, group_kind);
    let lane_kind = sub_group_by.and_then(kind);
    retain_groups(&mut config.sub_group_order, lane_kind);
    retain_groups(&mut config.hidden_sub_groups, lane_kind);
}

/// Checks the board fields a client sends; errors name the field path.
pub fn check(config: &ViewConfig, properties: &[Property]) -> Result<(), String> {
    for (field, groups) in [
        ("group_order", &config.group_order),
        ("hidden_groups", &config.hidden_groups),
        ("sub_group_order", &config.sub_group_order),
        ("hidden_sub_groups", &config.hidden_sub_groups),
    ] {
        if groups.len() > MAX_OPTIONS + 1 {
            return Err(format!("config.{field}"));
        }
    }
    let kind = |id: Option<Id>| {
        properties
            .iter()
            .find(|property| Some(property.id) == id)
            .map(|property| &property.kind)
    };
    if kind(config.group_by).is_some_and(|kind| !groupable(kind)) {
        return Err("config.group_by".to_owned());
    }
    if config.sub_group_by.is_some()
        && (config.sub_group_by == config.group_by
            || kind(config.sub_group_by).is_some_and(|kind| !laneable(kind)))
    {
        return Err("config.sub_group_by".to_owned());
    }
    Ok(())
}

/// One column of a board: its group, its name and colour, and the rows in it.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardColumn {
    /// The option id (a user id for a person), or `None` for the "No …" column.
    pub group: Option<String>,
    pub name: String,
    pub color: OptionColor,
    /// Indexes into the rows passed to [`columns`], in their order.
    pub rows: Vec<usize>,
}

/// A board's columns: the ones shown, in order, and the ones the view hides.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    /// The property the board groups by.
    pub property: Id,
    pub columns: Vec<BoardColumn>,
    pub hidden: Vec<BoardColumn>,
    /// Every group a card can move to, `(group, name)` in the board's order: the shown
    /// columns and the hidden and empty ones too ("Move to").
    pub targets: Vec<(Option<String>, String)>,
}

/// The groups a row of `kind` falls in: its options (each one for a multi-select), or `None`
/// when it has none. A status without a value counts as its first "to do" option, as it shows.
pub(crate) fn row_groups(kind: &PropertyKind, value: Option<&Value>) -> Vec<Option<String>> {
    // A value that does not fit the property (an option that is gone) groups as empty.
    let ids: Vec<String> = match value.and_then(|value| parse_value(kind, value).ok().flatten()) {
        Some(CellValue::Choice(id)) => vec![id],
        Some(CellValue::Choices(ids)) => ids,
        Some(CellValue::People(ids)) => ids.iter().map(Id::to_string).collect(),
        _ => Vec::new(),
    };
    if !ids.is_empty() {
        return ids.into_iter().map(Some).collect();
    }
    if let PropertyKind::Status(options) = kind
        && let Some(first) = options.iter().find(|o| o.group == StatusGroup::Todo)
    {
        return vec![Some(first.id.clone())];
    }
    vec![None]
}

/// The columns of a board view over `rows` (already filtered and sorted), or `None` when the
/// view groups by nothing it can group by; repair the config first.
///
/// Every option is a column, in the view's `group_order`, then the property's order. A
/// "No {property}" column for rows without a value comes first unless ordered; a status has
/// none, since an empty status shows as its first "to do" option. Columns in `hidden_groups`
/// are returned apart, and with `hide_empty_groups` empty columns are left out.
#[must_use]
pub fn columns(
    config: &ViewConfig,
    properties: &[Property],
    rows: &[DatabaseRow],
) -> Option<Board> {
    let property = properties
        .iter()
        .find(|property| Some(property.id) == config.group_by)
        .filter(|property| groupable(&property.kind))?;
    let options: Vec<(String, String, OptionColor)> = match &property.kind {
        PropertyKind::Select(options) | PropertyKind::MultiSelect(options) => options
            .iter()
            .map(|o| (o.id.clone(), o.name.clone(), o.color))
            .collect(),
        PropertyKind::Status(options) => options
            .iter()
            .map(|o| (o.id.clone(), o.name.clone(), o.color))
            .collect(),
        _ => Vec::new(),
    };
    let key = property.id.to_string();
    let mut all: Vec<BoardColumn> = Vec::new();
    if !matches!(property.kind, PropertyKind::Status(_)) {
        all.push(BoardColumn {
            group: None,
            name: format!("No {}", property.name),
            color: OptionColor::Default,
            rows: Vec::new(),
        });
    }
    all.extend(options.into_iter().map(|(id, name, color)| BoardColumn {
        group: Some(id),
        name,
        color,
        rows: Vec::new(),
    }));
    for (index, row) in rows.iter().enumerate() {
        for group in row_groups(&property.kind, row.values.get(&key)) {
            let at = match all.iter().position(|column| column.group == group) {
                Some(at) => at,
                // A person's groups are the people found on the rows.
                None => {
                    let name = group.clone().unwrap_or_default();
                    all.push(BoardColumn {
                        group,
                        name,
                        color: OptionColor::Default,
                        rows: Vec::new(),
                    });
                    all.len() - 1
                }
            };
            if all[at].rows.last() != Some(&index) {
                all[at].rows.push(index);
            }
        }
    }
    // Ordered groups first, then the rest in their default order.
    let mut ordered = Vec::with_capacity(all.len());
    for group in &config.group_order {
        if let Some(at) = all.iter().position(|column| &column.group == group) {
            ordered.push(all.remove(at));
        }
    }
    ordered.extend(all);
    let targets = ordered
        .iter()
        .map(|column| (column.group.clone(), column.name.clone()))
        .collect();
    let (hidden, shown): (Vec<_>, Vec<_>) = ordered
        .into_iter()
        .partition(|column| config.hidden_groups.contains(&column.group));
    let columns = shown
        .into_iter()
        .filter(|column| !(config.hide_empty_groups && column.rows.is_empty()))
        .collect();
    Some(Board {
        property: property.id,
        columns,
        hidden,
        targets,
    })
}

/// The form values of a cell of `kind` after its card moves from the column `from` to the
/// column `to` (`None`: the "No …" column), given its stored `value`; pass them to
/// `value_from_form`. A select or status takes the new option; a multi-select swaps the old
/// one for the new one and keeps the rest.
#[must_use]
pub fn moved(
    kind: &PropertyKind,
    value: Option<&Value>,
    from: Option<&str>,
    to: Option<&str>,
) -> Vec<String> {
    match kind {
        PropertyKind::MultiSelect(_) => {
            let mut ids: Vec<String> = value
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|id| Some(*id) != from)
                .map(str::to_owned)
                .collect();
            if let Some(to) = to
                && !ids.iter().any(|id| id == to)
            {
                ids.push(to.to_owned());
            }
            ids
        }
        _ => to.map(str::to_owned).into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::*;
    use crate::{PropertyType, TimestampMillis};

    fn property(name: &str, property_type: &str, config: Value) -> Property {
        Property::from_stored(
            &Id::now_v7().to_string(),
            name.to_owned(),
            property_type,
            &config.to_string(),
            0,
        )
        .unwrap()
    }

    fn row(values: Vec<(Id, Value)>) -> DatabaseRow {
        DatabaseRow {
            id: Id::now_v7(),
            title: String::new(),
            icon: None,
            position: 0,
            version: 0,
            created_at: TimestampMillis::from_millis(0),
            created_by: Id::nil(),
            updated_at: TimestampMillis::from_millis(0),
            updated_by: Id::nil(),
            has_content: false,
            values: values
                .into_iter()
                .map(|(id, value)| (id.to_string(), value))
                .collect(),
            hidden_links: BTreeMap::new(),
            preview: None,
        }
    }

    fn options(names: &[&str]) -> Value {
        json!({ "options": names.iter().map(|n| json!({ "id": n, "name": n, "color": "blue" })).collect::<Vec<_>>() })
    }

    fn groups(columns: &[BoardColumn]) -> Vec<(Option<&str>, Vec<usize>)> {
        columns
            .iter()
            .map(|c| (c.group.as_deref(), c.rows.clone()))
            .collect()
    }

    #[test]
    fn a_select_board_has_a_no_value_column_and_one_per_option() {
        let subject = property("Subject", "select", options(&["maths", "german"]));
        let rows = vec![
            row(vec![(subject.id, json!("german"))]),
            row(vec![]),
            row(vec![(subject.id, json!("maths"))]),
        ];
        let mut config = ViewConfig::default();
        config.repair(ViewType::Board, std::slice::from_ref(&subject));
        let board = columns(&config, std::slice::from_ref(&subject), &rows).unwrap();
        assert_eq!(board.columns[0].name, "No Subject");
        assert_eq!(
            groups(&board.columns),
            [
                (None, vec![1]),
                (Some("maths"), vec![2]),
                (Some("german"), vec![0])
            ]
        );
    }

    #[test]
    fn order_hidden_and_empty_columns_follow_the_view() {
        let subject = property("Subject", "select", options(&["a", "b", "c"]));
        let rows = vec![row(vec![(subject.id, json!("a"))])];
        let properties = std::slice::from_ref(&subject);
        let mut config = ViewConfig {
            group_by: Some(subject.id),
            group_order: vec![Some("c".to_owned()), None],
            hidden_groups: vec![Some("b".to_owned())],
            ..ViewConfig::default()
        };
        let board = columns(&config, properties, &rows).unwrap();
        let order: Vec<_> = board.columns.iter().map(|c| c.group.as_deref()).collect();
        assert_eq!(order, [Some("c"), None, Some("a")]);
        assert_eq!(board.hidden[0].group.as_deref(), Some("b"));
        config.hide_empty_groups = true;
        let board = columns(&config, properties, &rows).unwrap();
        assert_eq!(groups(&board.columns), [(Some("a"), vec![0])]);
    }

    #[test]
    fn a_card_can_move_to_hidden_and_empty_groups_too() {
        let subject = property("Subject", "select", options(&["a", "b", "c"]));
        let rows = vec![row(vec![(subject.id, json!("a"))])];
        let config = ViewConfig {
            group_by: Some(subject.id),
            group_order: vec![Some("c".to_owned())],
            hidden_groups: vec![Some("b".to_owned())],
            hide_empty_groups: true,
            ..ViewConfig::default()
        };
        let board = columns(&config, std::slice::from_ref(&subject), &rows).unwrap();
        // Only "a" shows, but every group is a place to move to, in the board's order.
        assert_eq!(groups(&board.columns), [(Some("a"), vec![0])]);
        let targets: Vec<_> = board
            .targets
            .iter()
            .map(|(group, name)| (group.as_deref(), name.as_str()))
            .collect();
        assert_eq!(
            targets,
            [
                (Some("c"), "c"),
                (None, "No Subject"),
                (Some("a"), "a"),
                (Some("b"), "b")
            ]
        );
    }

    #[test]
    fn an_empty_status_sits_in_its_first_to_do_column() {
        let status = property(
            "Status",
            "status",
            json!({ "options": [
            { "id": "todo", "name": "To do", "color": "gray", "group": "todo" },
            { "id": "done", "name": "Done", "color": "green", "group": "done" },
        ] }),
        );
        let rows = vec![row(vec![]), row(vec![(status.id, json!("done"))])];
        let mut config = ViewConfig::default();
        config.repair(ViewType::Board, std::slice::from_ref(&status));
        let board = columns(&config, std::slice::from_ref(&status), &rows).unwrap();
        assert_eq!(
            groups(&board.columns),
            [(Some("todo"), vec![0]), (Some("done"), vec![1])]
        );
    }

    #[test]
    fn a_multi_select_card_shows_in_each_of_its_columns() {
        let tags = property("Tags", "multi_select", options(&["x", "y"]));
        let rows = vec![row(vec![(tags.id, json!(["x", "y"]))])];
        let config = ViewConfig {
            group_by: Some(tags.id),
            ..ViewConfig::default()
        };
        let board = columns(&config, std::slice::from_ref(&tags), &rows).unwrap();
        assert_eq!(
            groups(&board.columns),
            [(None, vec![]), (Some("x"), vec![0]), (Some("y"), vec![0])]
        );
    }

    #[test]
    fn no_board_without_a_groupable_property() {
        let text = property("Notes", "text", json!({}));
        let mut config = ViewConfig::default();
        config.repair(ViewType::Board, std::slice::from_ref(&text));
        assert_eq!(config.group_by, None);
        assert!(columns(&config, &[text], &[]).is_none());
    }

    #[test]
    fn a_moved_card_takes_the_new_column_value() {
        let select = PropertyKind::parse(PropertyType::Select, None).unwrap();
        assert_eq!(
            moved(&select, Some(&json!("a")), Some("a"), Some("b")),
            ["b"]
        );
        assert!(moved(&select, Some(&json!("a")), Some("a"), None).is_empty());
        let multi = PropertyKind::parse(PropertyType::MultiSelect, None).unwrap();
        assert_eq!(
            moved(&multi, Some(&json!(["a", "c"])), Some("a"), Some("b")),
            ["c", "b"]
        );
        assert_eq!(moved(&multi, Some(&json!(["c"])), None, Some("c")), ["c"]);
        assert_eq!(moved(&multi, None, None, Some("b")), ["b"]);
    }
}
