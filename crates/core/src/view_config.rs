//! View configs: view types, columns, sorts, filters and calculations, checked against the
//! properties and repaired when they change.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::Id;
use crate::chart::ChartConfig;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    CalendarMode, CardPreview, CardSize, DEFAULT_WIDTH, DatePoint, FormConfig, MAX_CELL_ITEMS,
    MAX_FILTER_LEVELS, MAX_GROUP_CHILDREN, MAX_OPTION_ID_CHARS, MAX_PROPERTIES, MAX_RULES,
    MAX_SORTS, MAX_TEXT_CHARS, MAX_WIDTH, MIN_WIDTH, Property, PropertyKind, PropertyType,
    RELATIVE_DATES, TITLE_WIDTH, TimelineZoom,
};
use crate::{board, calendar, forms, gallery, timeline};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewType {
    #[default]
    Table,
    Board,
    List,
    Calendar,
    Gallery,
    Timeline,
    Chart,
    Form,
}

impl ViewType {
    /// Its name in English, which an unnamed view shows (apps translate it).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Table => "Table",
            Self::Board => "Board",
            Self::List => "List",
            Self::Calendar => "Calendar",
            Self::Gallery => "Gallery",
            Self::Timeline => "Timeline",
            Self::Chart => "Chart",
            Self::Form => "Form",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::Board => "board",
            Self::List => "list",
            Self::Calendar => "calendar",
            Self::Gallery => "gallery",
            Self::Timeline => "timeline",
            Self::Chart => "chart",
            Self::Form => "form",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "table" => Some(Self::Table),
            "board" => Some(Self::Board),
            "list" => Some(Self::List),
            "calendar" => Some(Self::Calendar),
            "gallery" => Some(Self::Gallery),
            "timeline" => Some(Self::Timeline),
            "chart" => Some(Self::Chart),
            "form" => Some(Self::Form),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    Asc,
    Desc,
}

/// How the children of a filter group combine.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupOp {
    #[default]
    And,
    Or,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOperator {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    IsEmpty,
    IsNotEmpty,
    #[serde(rename = "=")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = "<=")]
    Le,
    Is,
    IsNot,
    Before,
    After,
    OnOrBefore,
    OnOrAfter,
}

impl SortDirection {
    /// For people: "ascending", "descending".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Asc => "ascending",
            Self::Desc => "descending",
        }
    }
}

impl FilterOperator {
    /// For people: "is more than", "contains".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Equals | Self::Is | Self::Eq => "is",
            Self::NotEquals | Self::IsNot | Self::Ne => "is not",
            Self::Contains => "contains",
            Self::NotContains => "does not contain",
            Self::StartsWith => "starts with",
            Self::EndsWith => "ends with",
            Self::IsEmpty => "is empty",
            Self::IsNotEmpty => "is not empty",
            Self::Gt => "is more than",
            Self::Lt => "is less than",
            Self::Ge => "is at least",
            Self::Le => "is at most",
            Self::Before => "is before",
            Self::After => "is after",
            Self::OnOrBefore => "is on or before",
            Self::OnOrAfter => "is on or after",
        }
    }

    /// The name a rule stores (`"contains"`, `">"`), as an agent writes it.
    #[must_use]
    pub fn as_str(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    pub const ALL: [Self; 20] = [
        Self::Equals,
        Self::NotEquals,
        Self::Contains,
        Self::NotContains,
        Self::StartsWith,
        Self::EndsWith,
        Self::Eq,
        Self::Ne,
        Self::Gt,
        Self::Lt,
        Self::Ge,
        Self::Le,
        Self::Is,
        Self::IsNot,
        Self::Before,
        Self::After,
        Self::OnOrBefore,
        Self::OnOrAfter,
        Self::IsEmpty,
        Self::IsNotEmpty,
    ];
}

/// The operators a filter rule on a `property_type` property can use, each with the value it
/// takes. For a formula or rollup, pass [`PropertyKind::filter_type`].
#[must_use]
pub fn filter_operators(property_type: PropertyType) -> Vec<(FilterOperator, FilterValueKind)> {
    FilterOperator::ALL
        .into_iter()
        .filter_map(|operator| Some((operator, filter_value_kind(property_type, operator)?)))
        .collect()
}

/// What a filter rule's `value` holds, for a property type and operator.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterValueKind {
    /// The operator takes no value (`is_empty`, `is_not_empty`).
    Nothing,
    Text,
    Number,
    Ids,
    /// User ids, where `"me"` stands for the viewer.
    People,
    Bool,
    Date,
}

/// The value a rule takes, or `None` when the operator does not apply to the type.
/// A button has no value, and relations do not sort.
#[must_use]
pub fn sortable(kind: &PropertyKind) -> bool {
    !matches!(
        kind,
        PropertyKind::Button(_) | PropertyKind::Relation(_) | PropertyKind::Reference(_)
    )
}

/// The value an `operator` rule on a `property_type` property takes; `None`: the operator does
/// not fit the type. For a formula or rollup, pass [`PropertyKind::filter_type`].
#[must_use]
pub fn filter_value_kind(
    property_type: PropertyType,
    operator: FilterOperator,
) -> Option<FilterValueKind> {
    use FilterOperator as Op;
    use PropertyType as Type;
    let empty = matches!(operator, Op::IsEmpty | Op::IsNotEmpty);
    Some(match property_type {
        Type::Title | Type::Text | Type::Url | Type::Email | Type::Phone => match operator {
            Op::Equals
            | Op::NotEquals
            | Op::Contains
            | Op::NotContains
            | Op::StartsWith
            | Op::EndsWith => FilterValueKind::Text,
            _ if empty => FilterValueKind::Nothing,
            _ => return None,
        },
        Type::Number | Type::UniqueId => match operator {
            Op::Eq | Op::Ne | Op::Gt | Op::Lt | Op::Ge | Op::Le => FilterValueKind::Number,
            _ if empty => FilterValueKind::Nothing,
            _ => return None,
        },
        Type::Select | Type::Status => match operator {
            Op::Is | Op::IsNot => FilterValueKind::Ids,
            _ if empty => FilterValueKind::Nothing,
            _ => return None,
        },
        Type::MultiSelect | Type::Person => match operator {
            Op::Contains | Op::NotContains if property_type == Type::Person => {
                FilterValueKind::People
            }
            Op::Contains | Op::NotContains => FilterValueKind::Ids,
            _ if empty => FilterValueKind::Nothing,
            _ => return None,
        },
        // Only list rollups reach here. The others filter as numbers or dates.
        Type::Relation | Type::Reference | Type::Rollup => match operator {
            Op::Contains | Op::NotContains => FilterValueKind::Text,
            _ if empty => FilterValueKind::Nothing,
            _ => return None,
        },
        Type::Checkbox => match operator {
            Op::Is => FilterValueKind::Bool,
            _ => return None,
        },
        Type::Files if empty => FilterValueKind::Nothing,
        Type::Files => return None,
        Type::Date | Type::CreatedTime | Type::LastEditedTime => match operator {
            Op::Is | Op::Before | Op::After | Op::OnOrBefore | Op::OnOrAfter => {
                FilterValueKind::Date
            }
            _ if empty => FilterValueKind::Nothing,
            _ => return None,
        },
        Type::CreatedBy | Type::LastEditedBy => match operator {
            Op::Is | Op::IsNot => FilterValueKind::People,
            _ => return None,
        },
        // A list, person or page result (others filter as their result type).
        Type::Formula if empty => FilterValueKind::Nothing,
        Type::Button | Type::Formula => return None,
    })
}

pub(crate) fn valid_filter_date(text: &str) -> bool {
    RELATIVE_DATES.contains(&text) || DatePoint::parse(text).is_some()
}

/// A rule's value fits its kind; `null` always does (a half-made rule asks nothing).
fn rule_value_fits(kind: FilterValueKind, value: &Value) -> bool {
    if value.is_null() {
        return true;
    }
    let ids = |value: &Value, me: bool| {
        value.as_array().is_some_and(|items| {
            items.len() <= MAX_CELL_ITEMS
                && items.iter().all(|item| {
                    item.as_str().is_some_and(|id| {
                        (me && id == "me")
                            || (!id.is_empty() && id.chars().count() <= MAX_OPTION_ID_CHARS)
                    })
                })
        })
    };
    match kind {
        FilterValueKind::Nothing => false,
        FilterValueKind::Text => value
            .as_str()
            .is_some_and(|text| text.chars().count() <= MAX_TEXT_CHARS),
        FilterValueKind::Number => value.as_f64().is_some_and(f64::is_finite),
        FilterValueKind::Ids => ids(value, false),
        FilterValueKind::People => value.as_str() == Some("me") || ids(value, true),
        FilterValueKind::Bool => value.is_boolean(),
        FilterValueKind::Date => value.as_str().is_some_and(valid_filter_date),
    }
}

/// A footer calculation of a table column.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Calculation {
    CountAll,
    CountValues,
    CountUnique,
    CountEmpty,
    CountNotEmpty,
    PercentEmpty,
    PercentNotEmpty,
    Sum,
    Average,
    Median,
    Min,
    Max,
    Range,
    EarliestDate,
    LatestDate,
    DateRange,
    Checked,
    Unchecked,
    PercentChecked,
    PercentUnchecked,
}

impl Calculation {
    /// Whether the function applies to a property of `property_type`.
    const fn fits(self, property_type: PropertyType) -> bool {
        use Calculation as C;
        use PropertyType as Type;
        match self {
            C::CountAll => true,
            C::CountValues
            | C::CountUnique
            | C::CountEmpty
            | C::CountNotEmpty
            | C::PercentEmpty
            | C::PercentNotEmpty => !matches!(property_type, Type::Checkbox),
            C::Sum | C::Average | C::Median | C::Min | C::Max | C::Range => {
                matches!(property_type, Type::Number)
            }
            C::EarliestDate | C::LatestDate | C::DateRange => matches!(
                property_type,
                Type::Date | Type::CreatedTime | Type::LastEditedTime
            ),
            C::Checked | C::Unchecked | C::PercentChecked | C::PercentUnchecked => {
                matches!(property_type, Type::Checkbox)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewColumn {
    pub property_id: Id,
    /// 32 to 1,000 px.
    #[serde(default = "default_width")]
    pub width: u16,
    #[serde(default)]
    pub hidden: bool,
}

const fn default_width() -> u16 {
    DEFAULT_WIDTH
}

impl ViewColumn {
    /// A column with `width` kept in 32–1,000 px; without one, the default (wider for the title).
    #[must_use]
    pub fn new(property_id: Id, title: bool, width: Option<u64>, hidden: bool) -> Self {
        let width = match width {
            Some(width) => u16::try_from(width.clamp(u64::from(MIN_WIDTH), u64::from(MAX_WIDTH)))
                .unwrap_or(MAX_WIDTH),
            None if title => TITLE_WIDTH,
            None => DEFAULT_WIDTH,
        };
        Self {
            property_id,
            width,
            hidden,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewSort {
    pub property_id: Id,
    pub direction: SortDirection,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterRule {
    pub property_id: Id,
    pub operator: FilterOperator,
    /// Depends on the property type and operator; `null` asks nothing: the rule does not count.
    #[serde(default)]
    pub value: Value,
}

/// An AND/OR group of rules and groups, as task filters. The root group is level 1;
/// groups nest 3 levels, hold at most 10 children, and a filter has at most 20 rules. An empty
/// group, or one whose rules all lack a value, does not count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterGroup {
    pub op: GroupOp,
    pub children: Vec<FilterNode>,
}

/// A nested group (it has `op` and `children`) or a rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FilterNode {
    Group(FilterGroup),
    Rule(FilterRule),
}

impl FilterGroup {
    /// The root group of `rules`, all of which must match.
    #[must_use]
    pub fn all(rules: Vec<FilterRule>) -> Self {
        Self {
            op: GroupOp::And,
            children: rules.into_iter().map(FilterNode::Rule).collect(),
        }
    }

    /// Keeps the rules `keep` accepts; a group left empty goes (a group with one child stays).
    /// Returns how many rules went.
    fn retain_rules(&mut self, keep: &mut impl FnMut(&FilterRule) -> bool) -> usize {
        let mut dropped = 0;
        self.children.retain_mut(|child| match child {
            FilterNode::Rule(rule) => {
                let kept = keep(rule);
                dropped += usize::from(!kept);
                kept
            }
            FilterNode::Group(group) => {
                dropped += group.retain_rules(keep);
                !group.children.is_empty()
            }
        });
        dropped
    }

    /// An old flat filter holds up to [`MAX_RULES`] children, more than a group may: the overflow
    /// moves into a nested group with the same operator, which matches the same rows.
    fn nest_overflow(&mut self) {
        if !(MAX_GROUP_CHILDREN + 1..=MAX_RULES).contains(&self.children.len()) {
            return;
        }
        let mut overflow = Self {
            op: self.op,
            children: self.children.split_off(MAX_GROUP_CHILDREN - 1),
        };
        overflow.nest_overflow();
        self.children.push(FilterNode::Group(overflow));
    }

    fn rules_mut(&mut self, change: &mut impl FnMut(&mut FilterRule)) {
        for child in &mut self.children {
            match child {
                FilterNode::Rule(rule) => change(rule),
                FilterNode::Group(group) => group.rules_mut(change),
            }
        }
    }

    /// Checks the limits and each rule against its property's type. `path` names this group,
    /// `level` is its depth (the root is 1) and `rules` counts the rules seen so far.
    pub fn check(
        &self,
        path: &str,
        level: usize,
        types: &HashMap<Id, PropertyType>,
        rules: &mut usize,
    ) -> Result<(), String> {
        if level > MAX_FILTER_LEVELS {
            return Err(path.to_owned());
        }
        if self.children.len() > MAX_GROUP_CHILDREN {
            return Err(format!("{path}.children"));
        }
        for (index, child) in self.children.iter().enumerate() {
            let path = format!("{path}.children[{index}]");
            match child {
                FilterNode::Group(group) => group.check(&path, level + 1, types, rules)?,
                FilterNode::Rule(rule) => {
                    *rules += 1;
                    if *rules > MAX_RULES {
                        return Err("config.filter".to_owned());
                    }
                    let Some(property_type) = types.get(&rule.property_id) else {
                        continue;
                    };
                    let Some(kind) = filter_value_kind(*property_type, rule.operator) else {
                        return Err(format!("{path}.operator"));
                    };
                    if !rule_value_fits(kind, &rule.value) {
                        return Err(format!("{path}.value"));
                    }
                }
            }
        }
        Ok(())
    }
}

/// A view's saved layout. Rules, sorts, columns and cards that name a deleted property are dropped
/// when the view is read and saved. The `group_*`, `hidden_groups` and `card_properties` fields
/// belong to board views.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewConfig {
    /// The order of the properties; properties missing here show at the end.
    #[serde(default)]
    pub columns: Vec<ViewColumn>,
    /// At most 10.
    #[serde(default)]
    pub sorts: Vec<ViewSort>,
    #[serde(default)]
    pub filter: FilterGroup,
    #[serde(default)]
    pub wrap_cells: bool,
    /// Form: the questions and texts. Only form views have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<FormConfig>,
    /// Chart: the series and its optional grouping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<ChartConfig>,
    /// Board: the `select`, `status`, `multi_select` or `person` property whose groups are the
    /// columns (a card with several values shows in each of their columns). A board without one
    /// falls back to the first status, else the first select property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<Id>,
    /// Board: group ids in column order (option ids, or user ids for a person), `null` for the
    /// "No `<property>`" column. Groups missing here follow in the property's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_order: Vec<Option<String>>,
    /// Board: group ids (or `null`) of the columns listed under "Hidden groups".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_groups: Vec<Option<String>>,
    /// Board: the property whose groups are the lanes (rows of the same columns): a `select`,
    /// `status`, `multi_select`, `person` or `checkbox` property other than `group_by`. A
    /// checkbox's groups are `"true"` and `"false"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub_group_by: Option<Id>,
    /// Board: group ids in lane order, as `group_order`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sub_group_order: Vec<Option<String>>,
    /// Board: group ids (or `null`) of the hidden lanes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_sub_groups: Vec<Option<String>>,
    /// Board: hides the columns and lanes that have no cards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_empty_groups: bool,
    /// Board: the properties shown on each card, in order. The title always shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_properties: Vec<Id>,
    /// Table: the footer calculation of each property that has one. A function that does not fit
    /// the property's type (after a type change) is dropped.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub calculations: BTreeMap<Id, Calculation>,
    /// The template that "New" and "+" use in this view (`null`: an empty row). A deleted
    /// template reads as `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_template_id: Option<Id>,
    /// Calendar: the `date`, `created_time` or `last_edited_time` property that places the rows.
    /// A calendar without one takes the first `date` property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_property_id: Option<Id>,
    /// Calendar: a month grid (default) or one week.
    #[serde(default, skip_serializing_if = "CalendarMode::is_month")]
    pub calendar_mode: CalendarMode,
    /// Gallery: what a card shows above its title (default: the body's first image or text).
    #[serde(default, skip_serializing_if = "CardPreview::is_content")]
    pub card_preview: CardPreview,
    /// Gallery: the card width.
    #[serde(default, skip_serializing_if = "CardSize::is_medium")]
    pub card_size: CardSize,
    /// Gallery: the preview image fits its box instead of filling it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fit_image: bool,
    /// Timeline: the `date` property where a bar starts. A timeline without one takes the first
    /// `date` property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_property_id: Option<Id>,
    /// Timeline: the `date` property where a bar ends. Without one, a date range's end is the
    /// end and a single date is a one-day bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_property_id: Option<Id>,
    /// Timeline: the time scale.
    #[serde(default, skip_serializing_if = "TimelineZoom::is_month")]
    pub zoom: TimelineZoom,
    /// Timeline: the table pane left of the bars shows (absent: `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_table: Option<bool>,
    /// Timeline: the properties of the table pane, after the title.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_columns: Vec<Id>,
}

impl ViewConfig {
    /// Every property as a visible column, in property order.
    pub fn for_properties(properties: &[Property]) -> Self {
        Self {
            columns: properties.iter().map(Property::column).collect(),
            ..Self::default()
        }
    }

    /// The config of a new view of `view_type`: every property as a column, and for a board the
    /// default group property (`board::repair`). Cards and list lines show only the title until
    /// properties are picked.
    pub fn for_view(view_type: ViewType, properties: &[Property]) -> Self {
        let mut config = Self::for_properties(properties);
        config.repair(view_type, properties);
        config
    }

    /// Sorts by `property` too, after the sorts there are; a property already sorted by keeps
    /// its place and takes `direction`. `false` when the view already has [`MAX_SORTS`].
    pub fn add_sort(&mut self, property: Id, direction: SortDirection) -> bool {
        if let Some(sort) = self
            .sorts
            .iter_mut()
            .find(|sort| sort.property_id == property)
        {
            sort.direction = direction;
            return true;
        }
        if self.sorts.len() >= MAX_SORTS {
            return false;
        }
        self.sorts.push(ViewSort {
            property_id: property,
            direction,
        });
        true
    }

    /// Moves the sort at `index` one place up (it then applies first) or down.
    pub fn move_sort(&mut self, index: usize, up: bool) {
        let other = if up {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        };
        if let Some(other) = other
            && index < self.sorts.len()
            && other < self.sorts.len()
        {
            self.sorts.swap(index, other);
        }
    }

    /// Removes the sort at `index`, if there is one.
    pub fn remove_sort(&mut self, index: usize) {
        if index < self.sorts.len() {
            self.sorts.remove(index);
        }
    }

    /// Shows or hides `property` (one of `properties`) in a view of `view_type`: a table's
    /// column, or a board's or list's card property. The title always shows. A table that
    /// does not name every property yet names them all first, in the order it shows them, so
    /// the columns keep their places.
    pub fn set_shown(
        &mut self,
        view_type: ViewType,
        properties: &[Property],
        property: &Property,
        shown: bool,
    ) {
        if property.kind == PropertyKind::Title {
            return;
        }
        if matches!(view_type, ViewType::Table | ViewType::Chart) {
            for other in properties {
                if !self.columns.iter().any(|c| c.property_id == other.id) {
                    self.columns.push(other.column());
                }
            }
            if let Some(column) = self
                .columns
                .iter_mut()
                .find(|column| column.property_id == property.id)
            {
                column.hidden = !shown;
            }
            if !shown && let Some(chart) = &mut self.chart {
                chart.remove(property.id);
            }
        } else {
            self.card_properties.retain(|id| *id != property.id);
            if shown {
                self.card_properties.push(property.id);
            }
        }
    }

    /// Drops what names a property not in `properties`, repeats, sorts by a type that does not
    /// sort, and the board groups that do not fit their property (`board::repair`).
    pub fn repair(&mut self, view_type: ViewType, properties: &[Property]) {
        self.retain_known(properties);
        let kind = |id: Id| {
            properties
                .iter()
                .find(|property| property.id == id)
                .map(|property| &property.kind)
        };
        board::repair(self, view_type, properties);
        forms::repair(self, view_type, properties);
        calendar::repair(self, view_type, properties);
        crate::chart::repair(self, view_type, properties);
        gallery::repair(self, properties);
        timeline::repair(self, view_type, properties);
        self.sorts
            .retain(|sort| kind(sort.property_id).is_some_and(sortable));
        let mut cards = HashSet::new();
        self.card_properties.retain(|id| {
            kind(*id).is_some_and(|kind| *kind != PropertyKind::Title) && cards.insert(*id)
        });
        self.calculations.retain(|id, calculation| {
            kind(*id).is_some_and(|kind| calculation.fits(kind.filter_type()))
        });
    }

    /// Drops what names a property not in `properties` and repeated columns and sorts.
    fn retain_known(&mut self, properties: &[Property]) {
        let known: HashSet<Id> = properties.iter().map(|property| property.id).collect();
        let mut columns = HashSet::new();
        self.columns.retain(|column| {
            known.contains(&column.property_id) && columns.insert(column.property_id)
        });
        let mut sorts = HashSet::new();
        self.sorts
            .retain(|sort| known.contains(&sort.property_id) && sorts.insert(sort.property_id));
        self.filter
            .retain_rules(&mut |rule| known.contains(&rule.property_id));
        self.filter.nest_overflow();
    }

    /// Checks limits, widths and each rule against its property's type, then drops what names
    /// unknown properties. Errors name the field path.
    pub fn validate(&mut self, view_type: ViewType, properties: &[Property]) -> Result<(), String> {
        if self.sorts.len() > MAX_SORTS {
            return Err("config.sorts".to_owned());
        }
        for (index, sort) in self.sorts.iter().enumerate() {
            let kind = properties
                .iter()
                .find(|property| property.id == sort.property_id)
                .map(|property| &property.kind);
            if kind.is_some_and(|kind| !sortable(kind)) {
                return Err(format!("config.sorts[{index}].property_id"));
            }
        }
        if self.columns.len() > MAX_PROPERTIES * 2 {
            return Err("config.columns".to_owned());
        }
        for (index, column) in self.columns.iter().enumerate() {
            if !(MIN_WIDTH..=MAX_WIDTH).contains(&column.width) {
                return Err(format!("config.columns[{index}].width"));
            }
        }
        if self.card_properties.len() > MAX_PROPERTIES {
            return Err("config.card_properties".to_owned());
        }
        board::check(self, properties)?;
        forms::check(self)?;
        calendar::check(self, properties)?;
        crate::chart::check(self, view_type, properties)?;
        gallery::check(self, properties)?;
        timeline::check(self, properties)?;
        let types: HashMap<Id, PropertyType> = properties
            .iter()
            .map(|property| (property.id, property.kind.filter_type()))
            .collect();
        if self.calculations.len() > MAX_PROPERTIES {
            return Err("config.calculations".to_owned());
        }
        for (id, calculation) in &self.calculations {
            if types
                .get(id)
                .is_some_and(|property_type| !calculation.fits(*property_type))
            {
                return Err(format!("config.calculations.{id}"));
            }
        }
        self.filter.nest_overflow();
        self.filter.check("config.filter", 1, &types, &mut 0)?;
        self.repair(view_type, properties);
        Ok(())
    }

    /// Drops filter rules whose operator or value does not fit their property, such as a
    /// rule kept from before a type change or one naming a deleted option; returns how many.
    pub fn drop_unfit_rules(&mut self, properties: &[Property]) -> usize {
        let kinds: HashMap<Id, &PropertyKind> = properties
            .iter()
            .map(|property| (property.id, &property.kind))
            .collect();
        self.filter.retain_rules(&mut |rule| {
            kinds.get(&rule.property_id).is_none_or(|kind| {
                filter_value_kind(kind.filter_type(), rule.operator).is_some_and(|value_kind| {
                    rule_value_fits(value_kind, &rule.value)
                        && (value_kind != FilterValueKind::Ids
                            || rule.value.as_array().is_none_or(|ids| {
                                ids.iter()
                                    .filter_map(Value::as_str)
                                    .all(|id| kind.has_option(id))
                            }))
                })
            })
        })
    }

    pub fn remap(&mut self, properties: &HashMap<Id, Id>) {
        forms::remap(self, properties);
        let map = |id: &mut Id| {
            if let Some(copy) = properties.get(id) {
                *id = *copy;
            }
        };
        self.columns
            .iter_mut()
            .for_each(|column| map(&mut column.property_id));
        self.sorts
            .iter_mut()
            .for_each(|sort| map(&mut sort.property_id));
        self.filter
            .rules_mut(&mut |rule| map(&mut rule.property_id));
        if let Some(group_by) = &mut self.group_by {
            map(group_by);
        }
        if let Some(chart) = &mut self.chart {
            chart.metric.iter_mut().for_each(map);
            chart.group_by.iter_mut().for_each(map);
        }
        if let Some(date_property_id) = &mut self.date_property_id {
            map(date_property_id);
        }
        if let Some(sub_group_by) = &mut self.sub_group_by {
            map(sub_group_by);
        }
        if let CardPreview::Files(id) = &mut self.card_preview
            && let Ok(mut parsed) = id.parse::<Id>()
        {
            map(&mut parsed);
            *id = parsed.to_string();
        }
        for id in [&mut self.start_property_id, &mut self.end_property_id]
            .into_iter()
            .flatten()
        {
            map(id);
        }
        self.table_columns.iter_mut().for_each(map);
        self.card_properties.iter_mut().for_each(map);
        self.calculations = std::mem::take(&mut self.calculations)
            .into_iter()
            .map(|(mut id, calculation)| {
                map(&mut id);
                (id, calculation)
            })
            .collect();
    }
}

#[cfg(test)]
mod sort_tests {
    use crate::{Id, SortDirection, ViewConfig, ViewSort};

    fn ids(config: &ViewConfig) -> Vec<(Id, SortDirection)> {
        config
            .sorts
            .iter()
            .map(|sort| (sort.property_id, sort.direction))
            .collect()
    }

    #[test]
    fn sorts_are_added_ordered_and_removed() {
        let (a, b, c) = (Id::now_v7(), Id::now_v7(), Id::now_v7());
        let mut config = ViewConfig::default();
        assert!(config.add_sort(a, SortDirection::Asc));
        assert!(config.add_sort(b, SortDirection::Desc));
        assert!(config.add_sort(c, SortDirection::Asc));
        // Sorting by a property again changes its direction and keeps its place.
        assert!(config.add_sort(a, SortDirection::Desc));
        assert_eq!(
            ids(&config),
            [
                (a, SortDirection::Desc),
                (b, SortDirection::Desc),
                (c, SortDirection::Asc)
            ]
        );
        config.move_sort(2, true);
        assert_eq!(ids(&config)[1].0, c);
        config.move_sort(0, true);
        assert_eq!(ids(&config)[0].0, a, "the first cannot move up");
        config.remove_sort(0);
        assert_eq!(ids(&config).iter().map(|s| s.0).collect::<Vec<_>>(), [c, b]);
        config.remove_sort(9);
        assert_eq!(config.sorts.len(), 2);
        // At most MAX_SORTS.
        let mut full = ViewConfig {
            sorts: (0..crate::MAX_SORTS)
                .map(|_| ViewSort {
                    property_id: Id::now_v7(),
                    direction: SortDirection::Asc,
                })
                .collect(),
            ..ViewConfig::default()
        };
        assert!(!full.add_sort(a, SortDirection::Asc));
        assert_eq!(full.sorts.len(), crate::MAX_SORTS);
    }
}

#[cfg(test)]
mod view_tests {
    use serde_json::json;

    use crate::{DatabaseView, Id, Property, ViewConfig, ViewType, view_properties};

    fn property(name: &str, property_type: &str) -> Property {
        let config = if property_type == "select" {
            json!({ "options": [{ "id": "a", "name": "A", "color": "blue" }] })
        } else {
            json!({})
        };
        Property::from_stored(
            &Id::now_v7().to_string(),
            name.to_owned(),
            property_type,
            &config.to_string(),
            0,
        )
        .unwrap()
    }

    fn shown(properties: &[Property], view_type: ViewType, config: &ViewConfig) -> Vec<String> {
        let view = DatabaseView {
            id: Id::nil(),
            name: String::new(),
            view_type,
            config: config.clone(),
            position: 0,
        };
        view_properties(properties, &view)
            .into_iter()
            .map(|property| property.name.clone())
            .collect()
    }

    #[test]
    fn a_new_board_groups_by_a_select_and_shows_only_titles() {
        let properties = [
            property("Name", "title"),
            property("Notes", "text"),
            property("Subject", "select"),
        ];
        let board = ViewConfig::for_view(ViewType::Board, &properties);
        assert_eq!(board.group_by, Some(properties[2].id));
        assert_eq!(shown(&properties, ViewType::Board, &board), ["Name"]);
        let table = ViewConfig::for_view(ViewType::Table, &properties);
        assert_eq!(table.group_by, None);
        assert_eq!(shown(&properties, ViewType::Table, &table).len(), 3);
    }

    #[test]
    fn hiding_a_column_keeps_the_others_in_place() {
        let properties = [
            property("Name", "title"),
            property("Notes", "text"),
            property("Due", "text"),
        ];
        // A view that names only a column added later: the rest show after it.
        let mut table = ViewConfig::default();
        table.columns.push(properties[2].column());
        let before = shown(&properties, ViewType::Table, &table);
        table.set_shown(ViewType::Table, &properties, &properties[1], false);
        let after = shown(&properties, ViewType::Table, &table);
        assert_eq!(before, ["Due", "Name", "Notes"]);
        assert_eq!(after, ["Due", "Name"]);
    }

    #[test]
    fn properties_show_and_hide_per_view_type() {
        let properties = [property("Name", "title"), property("Notes", "text")];
        let mut table = ViewConfig::default();
        table.set_shown(ViewType::Table, &properties, &properties[1], false);
        assert_eq!(shown(&properties, ViewType::Table, &table), ["Name"]);
        table.set_shown(ViewType::Table, &properties, &properties[0], false);
        assert_eq!(shown(&properties, ViewType::Table, &table), ["Name"]);
        table.set_shown(ViewType::Table, &properties, &properties[1], true);
        assert_eq!(
            shown(&properties, ViewType::Table, &table),
            ["Name", "Notes"]
        );

        let mut list = ViewConfig::default();
        list.set_shown(ViewType::List, &properties, &properties[1], true);
        list.set_shown(ViewType::List, &properties, &properties[1], true);
        assert_eq!(shown(&properties, ViewType::List, &list), ["Name", "Notes"]);
        list.set_shown(ViewType::List, &properties, &properties[1], false);
        assert_eq!(shown(&properties, ViewType::List, &list), ["Name"]);
    }
}

/// A filter rule for people: "Hours is more than 16 h", "Priority is High, Low"; option ids
/// read as their names and numbers in their property's format.
#[must_use]
pub fn rule_text(property: &Property, rule: &FilterRule, formats: &crate::NumberFormats) -> String {
    let value = match &rule.value {
        Value::Null | Value::Object(_) => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(true) => "ticked".to_owned(),
        Value::Bool(false) => "not ticked".to_owned(),
        Value::Array(ids) => {
            let options = property.kind.options();
            ids.iter()
                .filter_map(Value::as_str)
                .map(|id| {
                    options
                        .iter()
                        .find(|(option, _)| *option == id)
                        .map_or(id, |(_, name)| name)
                })
                .collect::<Vec<_>>()
                .join(", ")
        }
        // 100, not 100.0; 0.2 on a percent as 20%.
        Value::Number(number) => number.as_f64().map_or_else(String::new, |n| {
            crate::number_config(property, formats)
                .map_or_else(|| n.to_string(), |config| crate::format_number(n, config))
        }),
    };
    format!("{} {} {value}", property.name, rule.operator.label())
        .trim_end()
        .to_owned()
}
