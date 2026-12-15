//! The property forms, read: a new property from the add-property form (`db_add_property`),
//! and one edit from the property editor (`db_property_edit`), each checked against the
//! database's other properties. The app loads what these read, stores what they return, and
//! runs [`settle`] after a change. Agent tools build the same fields, so every caller goes
//! through one set of rules.
//!
//! Fields are `(name, value)` pairs as a form posts them; a name can repeat.

use crate::edit::OptionEdit;
use crate::formula::{self, FormulaConfig};
use crate::rollups::{self, RollupConfig};
use crate::{
    DatabaseError, DatabaseView, Id, MAX_NAME_CHARS, OptionColor, Property, PropertyKind,
    PropertyType, RelationLimit, StatusGroup, ViewConfig, edit, property_config,
};

/// The first value of the field `name`, trimmed; empty when it is missing.
#[must_use]
pub fn one<'a>(fields: &'a [(String, String)], name: &str) -> &'a str {
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map_or("", |(_, value)| value.trim())
}

/// A name: trimmed, not empty, within the limit.
#[must_use]
pub fn name_of(raw: &str) -> Option<&str> {
    let name = raw.trim();
    (!name.is_empty() && name.chars().count() <= MAX_NAME_CHARS).then_some(name)
}

/// A formula error as a sentence for people.
#[must_use]
pub fn formula_message(error: &DatabaseError) -> String {
    match error {
        DatabaseError::FormulaInvalid(problem) => {
            format!("The formula was not saved: {}", problem.message)
        }
        other => other.to_string(),
    }
}

/// A rollup from the three fields `rollup_relation`, `rollup_property`, `rollup_function`.
#[must_use]
pub fn rollup_of(fields: &[(String, String)]) -> Option<RollupConfig> {
    rollups::from_parts(
        one(fields, "rollup_relation"),
        one(fields, "rollup_property"),
        one(fields, "rollup_function"),
    )
}

/// A new property as the add-property form describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct NewProperty {
    pub name: String,
    pub kind: PropertyKind,
    /// A relation that also shows on its target ("two_way"): the app adds the synced side
    /// (named by `relations::synced_name`) in the same transaction.
    pub two_way: bool,
}

impl NewProperty {
    /// A new status's default options ("Not started", "In progress", "Done", made when no
    /// options were typed) named through `tr`, the creator's translator: they are content from
    /// the moment they exist and are stored as named. Any other property is unchanged. An
    /// agent that creates one passes nothing and gets the English.
    #[must_use]
    pub fn with_default_names(mut self, tr: &dyn Fn(&str) -> String) -> Self {
        if let PropertyKind::Status(options) = &mut self.kind {
            let defaults = crate::model::default_status_options();
            let untouched = options.len() == defaults.len()
                && options.iter().zip(&defaults).all(|(option, default)| {
                    option.name == default.name && option.group == default.group
                });
            if untouched {
                for option in options.iter_mut() {
                    option.name = tr(&option.name);
                }
            }
        }
        self
    }
}

/// The new property of database `database` from the add-property form: `name`, `type` and
/// the type's fields (`options`, `format`, `expression`; a relation's `database`, `limit` and
/// `two_way`; a reference's `target` and `reference_limit`; a rollup's three fields).
///
/// `own` are the database's properties; `properties_of` gives another database's properties,
/// `None` for a database the caller cannot see or that does not exist. `references` are the
/// targets the app resolves (`"issue"`). The error is a sentence for people.
pub fn new_property(
    fields: &[(String, String)],
    database: Id,
    own: &[Property],
    properties_of: impl Fn(Id) -> Option<Vec<Property>>,
    references: &[&str],
) -> Result<NewProperty, String> {
    let Some(name) = name_of(one(fields, "name")) else {
        return Err("A property needs a name.".to_owned());
    };
    let Some(property_type) = PropertyType::parse(one(fields, "type")) else {
        return Err("Unknown property type.".to_owned());
    };
    let config = match property_type {
        PropertyType::Relation => {
            let target = one(fields, "database")
                .parse::<Id>()
                .ok()
                .filter(|target| *target == database || properties_of(*target).is_some());
            let Some(target) = target else {
                return Err("Pick the database to link to.".to_owned());
            };
            Some(serde_json::json!({
                "database_id": target,
                "limit": if one(fields, "limit") == "one" { "one" } else { "none" },
            }))
        }
        PropertyType::Reference => {
            let target = one(fields, "target");
            if !references.contains(&target) {
                return Err("Pick what the reference points at.".to_owned());
            }
            Some(serde_json::json!({
                "target": target,
                "limit": if one(fields, "reference_limit") == "one" { "one" } else { "none" },
            }))
        }
        PropertyType::Rollup => {
            let Some(config) = rollup_of(fields) else {
                return Err("Pick what the rollup calculates.".to_owned());
            };
            Some(serde_json::json!(config))
        }
        _ => property_config(
            property_type,
            one(fields, "options"),
            one(fields, "format"),
            one(fields, "expression"),
        ),
    };
    let kind = PropertyKind::parse(property_type, config.as_ref())
        .map_err(|field| format!("The property is invalid: {field}."))?;
    let kind = checked(database, own, None, name, kind, &properties_of)?;
    let two_way = matches!(kind, PropertyKind::Relation(_)) && one(fields, "two_way") == "on";
    Ok(NewProperty {
        name: name.to_owned(),
        kind,
        two_way,
    })
}

/// A formula checked against the other properties (which also stores its result type), and a
/// rollup against its relation and target property.
fn checked(
    database: Id,
    own: &[Property],
    id: Option<Id>,
    name: &str,
    kind: PropertyKind,
    properties_of: &impl Fn(Id) -> Option<Vec<Property>>,
) -> Result<PropertyKind, String> {
    match &kind {
        PropertyKind::Formula(_) => {
            let others: Vec<Property> = own.iter().filter(|p| Some(p.id) != id).cloned().collect();
            let candidate = Property {
                id: id.unwrap_or_else(Id::now_v7),
                name: name.to_owned(),
                kind,
                position: 0,
            };
            formula::checked(&others, candidate)
                .map(|property| property.kind)
                .map_err(|error| formula_message(&error))
        }
        PropertyKind::Rollup(config) => {
            let fits = rollups::check(database, own, config, |other| {
                if other == database {
                    own.to_vec()
                } else {
                    properties_of(other).unwrap_or_default()
                }
            });
            fits.map(|()| kind.clone())
                .map_err(|_| "That rollup does not fit its relation and property.".to_owned())
        }
        _ => Ok(kind),
    }
}

/// One edit of a property, read from the property editor.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Only the name (`name`, no `action`, or `action=rename`).
    Rename,
    Delete,
    /// A new config of the same type: number, date, formula or rollup settings. The app
    /// writes it and runs [`settle`].
    Config(PropertyKind),
    /// A relation's limit and its other side; the app applies it under the pair's lock with
    /// `edit::limit_change` and adds or deletes the synced side.
    Relation {
        limit: RelationLimit,
        two_way: bool,
    },
    /// An option change; the app applies `edit::edit_options` to the locked property and
    /// clears a deleted option's values with `edit::without_option`.
    Option(OptionEdit),
    /// A change of type; the app converts every value with `convert` (a dry run first, for
    /// the confirmation) and stores the result.
    Type(PropertyType),
}

/// An edit of `property` (of database `database`, with `own` its properties) from the
/// editor's fields: `action` with its fields. The name the form carries comes back too when
/// it differs (a settings form carries the name field, so a name typed before Save is kept).
pub fn change(
    fields: &[(String, String)],
    database: Id,
    property: &Property,
    own: &[Property],
    properties_of: impl Fn(Id) -> Option<Vec<Property>>,
) -> Result<(Option<String>, Change), String> {
    let field = |name: &str| one(fields, name);
    let action = field("action");
    let named = fields.iter().any(|(key, _)| key == "name");
    let rename = if named && !matches!(action, "delete" | "option" | "type") {
        let Some(name) = name_of(field("name")) else {
            return Err("A property needs a name.".to_owned());
        };
        (name != property.name).then(|| name.to_owned())
    } else {
        None
    };
    let change = match action {
        "delete" => Change::Delete,
        "number" => Change::Config(PropertyKind::Number(edit::number_config(
            field("format"),
            field("currency"),
            field("other"),
            field("unit"),
            field("decimals"),
        )?)),
        "date" => {
            let config = serde_json::json!({
                "date_format": field("date_format"),
                "time_format": field("time_format"),
            });
            // A created or edited time takes a date property's format settings too.
            let property_type = match property.kind.property_type() {
                kind @ (PropertyType::CreatedTime | PropertyType::LastEditedTime) => kind,
                _ => PropertyType::Date,
            };
            Change::Config(
                PropertyKind::parse(property_type, Some(&config))
                    .map_err(|_| "Pick a date and a time format.".to_owned())?,
            )
        }
        "formula" => {
            let kind = PropertyKind::Formula(FormulaConfig {
                expression: field("expression").to_owned(),
                ..FormulaConfig::default()
            });
            Change::Config(checked(
                database,
                own,
                Some(property.id),
                &property.name,
                kind,
                &properties_of,
            )?)
        }
        "rollup" => {
            let config = rollup_of(fields)
                .ok_or_else(|| "That rollup does not fit its relation and property.".to_owned())?;
            Change::Config(checked(
                database,
                own,
                Some(property.id),
                &property.name,
                PropertyKind::Rollup(config),
                &properties_of,
            )?)
        }
        "relation" => Change::Relation {
            limit: if field("limit") == "one" {
                RelationLimit::One
            } else {
                RelationLimit::None
            },
            two_way: field("two_way") == "on",
        },
        "option" => Change::Option(option_edit(fields)?),
        "type" => Change::Type(PropertyType::parse(field("to")).ok_or("Pick a type.")?),
        _ => {
            if !named {
                return Err("A property needs a name.".to_owned());
            }
            Change::Rename
        }
    };
    if let Change::Config(kind) = &change
        && kind.property_type() != property.kind.property_type()
    {
        return Err("Those settings do not fit this property.".to_owned());
    }
    Ok((rename, change))
}

fn option_edit(fields: &[(String, String)]) -> Result<OptionEdit, String> {
    let field = |name: &str| one(fields, name);
    let option = field("option").to_owned();
    let change = match field("op") {
        "rename" => Some(OptionEdit::Rename {
            id: option,
            name: field("name").to_owned(),
        }),
        "color" => OptionColor::parse(field("color"))
            .map(|color| OptionEdit::Recolor { id: option, color }),
        "add" => Some(OptionEdit::Add {
            name: field("name").to_owned(),
            group: StatusGroup::parse(field("group")),
        }),
        "delete" => Some(OptionEdit::Delete { id: option }),
        "up" | "down" => Some(OptionEdit::Move {
            id: option,
            up: field("op") == "up",
        }),
        "group" => StatusGroup::parse(field("group"))
            .map(|group| OptionEdit::Regroup { id: option, group }),
        _ => None,
    };
    change.ok_or_else(|| "Unknown option change.".to_owned())
}

/// What [`settle`] found to write after a property changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settled {
    /// Formulas whose result type changed with it, with their new kind.
    pub retyped: Vec<(Id, PropertyKind)>,
    /// Views that no longer fit (rules, sorts, a board grouping), repaired.
    pub views: Vec<(Id, ViewConfig)>,
}

/// After a property changed (or was deleted): `properties` as they are now, and the views
/// whose settings could be read. A view whose settings cannot be read keeps them until it is
/// itself changed, so the app leaves it out.
#[must_use]
pub fn settle(properties: &[Property], views: &[DatabaseView]) -> Settled {
    let mut properties = properties.to_vec();
    let mut retyped = Vec::new();
    for (index, config) in formula::retyped(&properties) {
        let kind = PropertyKind::Formula(config);
        retyped.push((properties[index].id, kind.clone()));
        properties[index].kind = kind;
    }
    let views = views
        .iter()
        .filter_map(|view| {
            let mut config = view.config.clone();
            config.drop_unfit_rules(&properties);
            config.repair(view.view_type, &properties);
            (config != view.config).then_some((view.id, config))
        })
        .collect();
    Settled { retyped, views }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NumberConfig, RelationConfig};

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn property(name: &str, kind: PropertyKind) -> Property {
        Property {
            id: Id::now_v7(),
            name: name.to_owned(),
            kind,
            position: 0,
        }
    }

    #[test]
    fn a_new_property_is_read_and_checked() {
        let db = Id::now_v7();
        let hours = property("Hours", PropertyKind::Number(NumberConfig::default()));
        let own = vec![property("Name", PropertyKind::Title), hours.clone()];
        let none = |_| None;

        let select = new_property(
            &fields(&[
                ("name", " Stage "),
                ("type", "select"),
                ("options", "Open\nDone"),
            ]),
            db,
            &own,
            none,
            &[],
        )
        .unwrap();
        assert_eq!(select.name, "Stage");
        assert_eq!(select.kind.options().len(), 2);

        let formula = new_property(
            &fields(&[
                ("name", "Double"),
                ("type", "formula"),
                ("expression", "prop(\"Hours\") * 2"),
            ]),
            db,
            &own,
            none,
            &[],
        )
        .unwrap();
        assert!(matches!(formula.kind, PropertyKind::Formula(_)));
        let wrong = new_property(
            &fields(&[
                ("name", "Bad"),
                ("type", "formula"),
                ("expression", "prop(\"Nope\")"),
            ]),
            db,
            &own,
            none,
            &[],
        );
        assert!(wrong.unwrap_err().starts_with("The formula was not saved"));

        assert_eq!(
            new_property(
                &fields(&[("name", ""), ("type", "text")]),
                db,
                &own,
                none,
                &[]
            ),
            Err("A property needs a name.".to_owned())
        );
        // A relation to a database the caller cannot see is refused like a missing one.
        let hidden = Id::now_v7().to_string();
        assert_eq!(
            new_property(
                &fields(&[
                    ("name", "Link"),
                    ("type", "relation"),
                    ("database", &hidden)
                ]),
                db,
                &own,
                none,
                &[],
            ),
            Err("Pick the database to link to.".to_owned())
        );
        let to_self = db.to_string();
        let relation = new_property(
            &fields(&[
                ("name", "Parent"),
                ("type", "relation"),
                ("database", &to_self),
                ("two_way", "on"),
            ]),
            db,
            &own,
            none,
            &[],
        )
        .unwrap();
        assert!(relation.two_way);
        assert_eq!(
            new_property(
                &fields(&[("name", "Issue"), ("type", "reference"), ("target", "page")]),
                db,
                &own,
                none,
                &["issue"],
            ),
            Err("Pick what the reference points at.".to_owned())
        );
        assert!(
            new_property(
                &fields(&[
                    ("name", "Issue"),
                    ("type", "reference"),
                    ("target", "issue")
                ]),
                db,
                &own,
                none,
                &["issue"],
            )
            .is_ok()
        );
    }

    #[test]
    fn a_rollup_must_fit_its_relation() {
        let db = Id::now_v7();
        let other = Id::now_v7();
        let target_hours = property("Hours", PropertyKind::Number(NumberConfig::default()));
        let relation = property(
            "Tasks",
            PropertyKind::Relation(RelationConfig {
                database_id: other,
                ..RelationConfig::synced(other, Id::now_v7()).one_way()
            }),
        );
        let own = vec![property("Name", PropertyKind::Title), relation.clone()];
        let target = vec![property("Name", PropertyKind::Title), target_hours.clone()];
        let of = |id: Id| (id == other).then(|| target.clone());
        let rollup = new_property(
            &fields(&[
                ("name", "Total"),
                ("type", "rollup"),
                ("rollup_relation", &relation.id.to_string()),
                ("rollup_property", &target_hours.id.to_string()),
                ("rollup_function", "sum"),
            ]),
            db,
            &own,
            of,
            &[],
        );
        assert!(matches!(rollup.unwrap().kind, PropertyKind::Rollup(_)));
        let missing = new_property(
            &fields(&[
                ("name", "Total"),
                ("type", "rollup"),
                ("rollup_relation", &relation.id.to_string()),
                ("rollup_property", &Id::now_v7().to_string()),
                ("rollup_function", "sum"),
            ]),
            db,
            &own,
            of,
            &[],
        );
        assert_eq!(
            missing,
            Err("That rollup does not fit its relation and property.".to_owned())
        );
    }

    #[test]
    fn an_edit_is_read_with_its_rename() {
        let db = Id::now_v7();
        let hours = property("Hours", PropertyKind::Number(NumberConfig::default()));
        let own = vec![property("Name", PropertyKind::Title), hours.clone()];
        let none = |_| None;
        assert_eq!(
            change(&fields(&[("name", "Time")]), db, &hours, &own, none),
            Ok((Some("Time".to_owned()), Change::Rename))
        );
        let (rename, number) = change(
            &fields(&[
                ("action", "number"),
                ("name", "Hours"),
                ("format", "percent"),
            ]),
            db,
            &hours,
            &own,
            none,
        )
        .unwrap();
        assert_eq!(rename, None);
        assert!(matches!(number, Change::Config(PropertyKind::Number(_))));
        assert_eq!(
            change(
                &fields(&[("action", "type"), ("to", "text")]),
                db,
                &hours,
                &own,
                none
            ),
            Ok((None, Change::Type(PropertyType::Text)))
        );
        assert_eq!(
            change(
                &fields(&[("action", "option"), ("op", "zap")]),
                db,
                &hours,
                &own,
                none
            ),
            Err("Unknown option change.".to_owned())
        );
        // Settings of another type are refused rather than changing the type by the back door.
        assert_eq!(
            change(
                &fields(&[
                    ("action", "date"),
                    ("date_format", "iso"),
                    ("time_format", "24h")
                ]),
                db,
                &hours,
                &own,
                none
            ),
            Err("Those settings do not fit this property.".to_owned())
        );
    }

    #[test]
    fn settling_retypes_formulas_and_repairs_views() {
        let hours = property("Hours", PropertyKind::Number(NumberConfig::default()));
        let mut own = vec![property("Name", PropertyKind::Title), hours.clone()];
        let formula = new_property(
            &fields(&[
                ("name", "Same"),
                ("type", "formula"),
                ("expression", "prop(\"Hours\")"),
            ]),
            Id::now_v7(),
            &own,
            |_| None,
            &[],
        )
        .unwrap();
        own.push(property("Same", formula.kind));
        // Hours becomes text: the formula now gives text and is retyped.
        own[1].kind = PropertyKind::Text;
        let settled = settle(&own, &[]);
        assert_eq!(settled.retyped.len(), 1);
        assert_eq!(settled.retyped[0].0, own[2].id);
    }

    #[test]
    fn a_new_status_names_its_default_options_in_the_creators_language() {
        let german = |text: &str| match text {
            "Not started" => "Nicht begonnen".to_owned(),
            "In progress" => "In Arbeit".to_owned(),
            "Done" => "Erledigt".to_owned(),
            other => other.to_owned(),
        };
        let made = |_: &str| {
            new_property(
                &fields(&[("name", "Stand"), ("type", "status")]),
                Id::now_v7(),
                &[],
                |_| None,
                &[],
            )
            .unwrap()
            .with_default_names(&german)
        };
        let names = |new: &NewProperty| -> Vec<String> {
            new.kind
                .options()
                .iter()
                .map(|(_, name)| (*name).to_owned())
                .collect()
        };
        assert_eq!(
            names(&made("")),
            ["Nicht begonnen", "In Arbeit", "Erledigt"]
        );
        // Without a translator (an agent), the English defaults stay.
        let english = new_property(
            &fields(&[("name", "Stand"), ("type", "status")]),
            Id::now_v7(),
            &[],
            |_| None,
            &[],
        )
        .unwrap()
        .with_default_names(&str::to_owned);
        assert_eq!(names(&english), ["Not started", "In progress", "Done"]);
    }
}
