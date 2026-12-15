//! Cell values from HTML form fields, for UIs that edit a row with a plain form.

use serde_json::{Value, json};

use crate::{
    DatePoint, FilterValueKind, Id, MAX_CELL_ITEMS, MAX_EMAIL_CHARS, MAX_LINKS, MAX_PHONE_CHARS,
    MAX_TEXT_CHARS, MAX_URL_CHARS, NumberConfig, Property, PropertyKind, PropertyType,
    RelationLimit, numbers,
};

/// The JSON value of a property of `kind` from the submitted values of its field, ready for
/// [`crate::parse_value`]. Text that is not a valid value is passed through, so `parse_value`
/// rejects it.
///
/// - text, URL, email, phone: one value, trimmed; empty is no value;
/// - number: one value, read with `numbers::parse_text` under the property's format (a
///   percent is typed as 20 and stored as 0.2; `20,5`, `20%`, `12 kg` are accepted);
/// - select, status: one option id;
/// - multi-select: one value per chosen option id;
/// - relation: one value per linked row id (check it with `relations::parse_ids`);
/// - date: the start, then optionally the end (`YYYY-MM-DD` or an RFC 3339 time);
/// - checkbox: any value is ticked, none is unticked.
///
/// Numbers are read in English, as an agent or an import sends them; a person's form goes
/// through [`value_from_form_in`] with their [`numbers::NumberStyle`].
#[must_use]
pub fn value_from_form(kind: &PropertyKind, values: &[&str]) -> Value {
    value_from_form_in(kind, values, &crate::numbers::NumberStyle::ENGLISH)
}

/// [`value_from_form`] for a person who types numbers in `style` (`1.234` is 1234 in German).
#[must_use]
pub fn value_from_form_in(
    kind: &PropertyKind,
    values: &[&str],
    style: &crate::numbers::NumberStyle,
) -> Value {
    let filled: Vec<&str> = values
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .collect();
    let Some(first) = filled.first() else {
        return Value::Null;
    };
    match kind {
        PropertyKind::Number(config) => numbers::parse_text_in(first, config, style)
            .map_or_else(|| json!(first), |number| json!(number)),
        PropertyKind::MultiSelect(_) | PropertyKind::Relation(_) | PropertyKind::Reference(_) => {
            json!(filled)
        }
        PropertyKind::Date(_) => json!({ "start": first, "end": filled.get(1) }),
        PropertyKind::Checkbox => json!(true),
        _ => json!(first),
    }
}

/// The colours new options get, in turn.
const OPTION_COLORS: [&str; 9] = [
    "blue", "green", "orange", "purple", "red", "yellow", "pink", "brown", "gray",
];

/// The config of a new property from an add-property form, ready for
/// [`PropertyKind::parse`]: `options` is one option per line for a select or multi-select
/// (each gets the next colour; a name may hold a comma), `format` a [`crate::NumberFormat`] name for a number
/// (`currency` is in euros), `expression` a formula. `None` gives the type's default, such as
/// a status's To do, In progress and Done.
#[must_use]
pub fn property_config(
    property_type: PropertyType,
    options: &str,
    format: &str,
    expression: &str,
) -> Option<Value> {
    match property_type {
        PropertyType::Number => Some(match format.trim() {
            "currency" => json!({ "format": "currency", "currency": "EUR" }),
            "" => json!({ "format": "number" }),
            format => json!({ "format": format }),
        }),
        PropertyType::Select | PropertyType::MultiSelect => {
            let options: Vec<Value> = options
                .lines()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .enumerate()
                .map(|(at, name)| {
                    json!({ "name": name, "color": OPTION_COLORS[at % OPTION_COLORS.len()] })
                })
                .collect();
            Some(json!({ "options": options }))
        }
        PropertyType::Formula => Some(json!({ "expression": expression.trim() })),
        _ => None,
    }
}

/// A filter rule's value from the text of a form field, for a condition that takes `kind`.
/// A number is read like a cell's under `number`, the format of the property it filters
/// (`display::number_config`): "is more than 20" on a percent means 20%, stored as 0.2.
/// The error says what is missing, for people. Numbers are read in English;
/// [`filter_value_in`] reads a person's.
pub fn filter_value(
    kind: FilterValueKind,
    text: &str,
    number: Option<&NumberConfig>,
) -> Result<Value, &'static str> {
    filter_value_in(kind, text, number, &crate::numbers::NumberStyle::ENGLISH)
}

/// [`filter_value`] for a person who types numbers in `style`.
pub fn filter_value_in(
    kind: FilterValueKind,
    text: &str,
    number: Option<&NumberConfig>,
    style: &crate::numbers::NumberStyle,
) -> Result<Value, &'static str> {
    let text = text.trim();
    match kind {
        FilterValueKind::Nothing => Ok(Value::Null),
        _ if text.is_empty() => Err("The condition needs a value."),
        FilterValueKind::Number => {
            numbers::parse_text_in(text, number.unwrap_or(&NumberConfig::default()), style)
                .map(|number| json!(number))
                .ok_or("The condition needs a number.")
        }
        FilterValueKind::Ids | FilterValueKind::People => Ok(json!([text])),
        FilterValueKind::Bool => text
            .parse::<bool>()
            .map(Value::Bool)
            .map_err(|_| "The condition needs true or false."),
        FilterValueKind::Date if !crate::view_config::valid_filter_date(text) => {
            Err("Enter a date, like 2026-11-20.")
        }
        FilterValueKind::Text | FilterValueKind::Date => Ok(json!(text)),
    }
}

/// Why `parse_value` refused `raw` for a property of `kind`, as a short sentence that says
/// what to enter instead. Call it after a refusal; `raw` is what `value_from_form` gave.
#[must_use]
pub fn refusal(kind: &PropertyKind, raw: &Value) -> String {
    let text = raw.as_str().unwrap_or_default();
    match kind {
        PropertyKind::Text if text.chars().count() > MAX_TEXT_CHARS => {
            format!("Keep it under {MAX_TEXT_CHARS} characters.")
        }
        PropertyKind::Number(_) => "Enter a number, like 12 or 0.5.".to_owned(),
        PropertyKind::Url if text.chars().count() > MAX_URL_CHARS => {
            format!("Keep the link under {MAX_URL_CHARS} characters.")
        }
        PropertyKind::Url => "Enter a link that starts with http:// or https://.".to_owned(),
        PropertyKind::Email if text.chars().count() > MAX_EMAIL_CHARS => {
            format!("Keep the address under {MAX_EMAIL_CHARS} characters.")
        }
        PropertyKind::Email => "Enter an email address, like name@example.com.".to_owned(),
        PropertyKind::Phone if text.chars().count() > MAX_PHONE_CHARS => {
            format!("Keep the number under {MAX_PHONE_CHARS} characters.")
        }
        PropertyKind::Phone => "Enter a phone number, like +49 761 123456.".to_owned(),
        PropertyKind::Select(_) | PropertyKind::Status(_) => "Pick one of the options.".to_owned(),
        PropertyKind::Relation(config) if config.limit == RelationLimit::One => {
            "Link one row at most.".to_owned()
        }
        PropertyKind::Relation(_) => format!("Link up to {MAX_LINKS} rows, each once."),
        PropertyKind::Reference(config) if config.limit == RelationLimit::One => {
            "Pick one at most.".to_owned()
        }
        PropertyKind::Reference(_) => format!("Pick up to {MAX_LINKS}, each once."),
        PropertyKind::MultiSelect(_) => {
            format!("Pick up to {MAX_CELL_ITEMS} of the options, each once.")
        }
        PropertyKind::Date(_) => {
            let point = |key: &str| raw.get(key).and_then(Value::as_str).map(DatePoint::parse);
            match (point("start"), point("end")) {
                (Some(Some(start)), Some(Some(end))) => {
                    if std::mem::discriminant(&start) != std::mem::discriminant(&end) {
                        "Give both ends as dates, or both with a time.".to_owned()
                    } else {
                        "The end date is before the start date.".to_owned()
                    }
                }
                _ => "Enter a date, like 2026-11-20.".to_owned(),
            }
        }
        _ => "This field does not take that value.".to_owned(),
    }
}

/// The kinds a row form writes as a value (relations are links, see [`RowForm::relations`];
/// the rest are computed or set by the app).
#[must_use]
pub fn is_row_field(kind: &PropertyKind) -> bool {
    matches!(
        kind,
        PropertyKind::Text
            | PropertyKind::Number(_)
            | PropertyKind::Select(_)
            | PropertyKind::MultiSelect(_)
            | PropertyKind::Status(_)
            | PropertyKind::Date(_)
            | PropertyKind::Checkbox
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::Reference(_)
    )
}

/// The longest row title kept; the rest is cut.
pub const MAX_TITLE_CHARS: usize = 500;

/// A row's whole form, read: the app writes all of it in one transaction or nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct RowForm {
    /// The `title` field, trimmed and cut to [`MAX_TITLE_CHARS`].
    pub title: String,
    /// Every [`is_row_field`] property's value as stored, `None` to clear it.
    pub values: Vec<(Id, Option<Value>)>,
    /// Every relation's submitted row ids, in order, without repeats. The app diffs them
    /// against what the form showed (`relations::edited`) and checks the limit on what that
    /// leaves (`relations::parse_ids`).
    pub relations: Vec<(Id, Vec<Id>)>,
}

/// A row form's fields (`title`, and `p_{property id}` per property; a name can repeat) read
/// against `properties`. A value that does not fit is refused with the property's name and the
/// reason, and nothing is written. Numbers are read in `style`, the person's marks.
pub fn row_form(
    properties: &[Property],
    fields: &[(String, String)],
    style: &crate::numbers::NumberStyle,
) -> Result<RowForm, String> {
    let submitted = |property: &Property| -> Vec<&str> {
        let name = format!("p_{}", property.id);
        fields
            .iter()
            .filter(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    };
    let mut values = Vec::new();
    let mut relations = Vec::new();
    for property in properties {
        if is_row_field(&property.kind) {
            let raw = value_from_form_in(&property.kind, &submitted(property), style);
            match crate::parse_value(&property.kind, &raw) {
                Ok(value) => values.push((property.id, value.map(|value| value.to_json()))),
                Err(()) => {
                    return Err(format!(
                        "{}: {}",
                        property.name,
                        refusal(&property.kind, &raw)
                    ));
                }
            }
        } else if matches!(property.kind, PropertyKind::Relation(_)) {
            let mut ids = Vec::new();
            for value in submitted(property) {
                match value.trim().parse::<Id>() {
                    Ok(id) if !ids.contains(&id) => ids.push(id),
                    Ok(_) => {}
                    Err(_) if value.trim().is_empty() => {}
                    Err(_) => {
                        let message = refusal(&property.kind, &json!([value]));
                        return Err(format!("{}: {message}", property.name));
                    }
                }
            }
            relations.push((property.id, ids));
        }
    }
    let title = fields
        .iter()
        .find(|(key, _)| key == "title")
        .map_or("", |(_, value)| value.trim())
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect();
    Ok(RowForm {
        title,
        values,
        relations,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{filter_value, property_config, refusal, row_form, value_from_form};
    use crate::{
        FilterValueKind, Id, NumberConfig, Property, PropertyKind, PropertyType, RelationConfig,
        parse_value,
    };

    fn kind(property_type: PropertyType) -> PropertyKind {
        PropertyKind::parse(property_type, None).unwrap()
    }

    #[test]
    fn form_fields_become_values_that_parse() {
        let number = kind(PropertyType::Number);
        assert_eq!(value_from_form(&number, &[" 12.5 "]), json!(12.5));
        assert_eq!(value_from_form(&number, &["12,5"]), json!(12.5));
        let percent =
            PropertyKind::parse(PropertyType::Number, Some(&json!({ "format": "percent" })))
                .unwrap();
        assert_eq!(value_from_form(&percent, &["20"]), json!(0.2));
        assert_eq!(value_from_form(&percent, &["20%"]), json!(0.2));
        assert!(parse_value(&percent, &value_from_form(&percent, &["20 kg"])).is_err());
        assert!(parse_value(&number, &value_from_form(&number, &["twelve"])).is_err());

        let date = kind(PropertyType::Date);
        assert_eq!(
            value_from_form(&date, &["2026-11-20", ""]),
            json!({ "start": "2026-11-20", "end": null })
        );
        assert!(
            parse_value(
                &date,
                &value_from_form(&date, &["2026-11-20", "2026-11-22"])
            )
            .is_ok()
        );

        let checkbox = kind(PropertyType::Checkbox);
        assert_eq!(value_from_form(&checkbox, &["on"]), json!(true));
        assert_eq!(value_from_form(&checkbox, &[]), json!(null));

        let text = kind(PropertyType::Text);
        assert_eq!(value_from_form(&text, &["  "]), json!(null));
        assert_eq!(value_from_form(&text, &[" hi "]), json!("hi"));
    }

    #[test]
    fn add_property_fields_become_configs_that_parse() {
        // One option per line, so a name can hold a comma; Windows line ends too.
        let select =
            property_config(PropertyType::Select, " Low\r\n\n High, higher \n", "", "").unwrap();
        let PropertyKind::Select(options) =
            PropertyKind::parse(PropertyType::Select, Some(&select)).unwrap()
        else {
            panic!("a select");
        };
        let names: Vec<&str> = options.iter().map(|option| option.name.as_str()).collect();
        assert_eq!(names, ["Low", "High, higher"]);

        let money = property_config(PropertyType::Number, "", "currency", "").unwrap();
        assert!(PropertyKind::parse(PropertyType::Number, Some(&money)).is_ok());
        let unknown = property_config(PropertyType::Number, "", "roman", "").unwrap();
        assert!(PropertyKind::parse(PropertyType::Number, Some(&unknown)).is_err());

        let formula = property_config(PropertyType::Formula, "", "", " 1 + 1 ").unwrap();
        assert_eq!(formula, json!({ "expression": "1 + 1" }));
        assert_eq!(property_config(PropertyType::Status, "a", "", ""), None);
    }

    #[test]
    fn filter_values_fit_their_condition() {
        assert_eq!(
            filter_value(FilterValueKind::Nothing, "x", None),
            Ok(json!(null))
        );
        assert!(filter_value(FilterValueKind::Text, " ", None).is_err());
        assert_eq!(
            filter_value(FilterValueKind::Number, "2,5", None),
            Ok(json!(2.5))
        );
        assert!(filter_value(FilterValueKind::Number, "two", None).is_err());
        let percent = NumberConfig {
            format: crate::NumberFormat::Percent,
            ..NumberConfig::default()
        };
        assert_eq!(
            filter_value(FilterValueKind::Number, "20", Some(&percent)),
            Ok(json!(0.2))
        );
        assert_eq!(
            filter_value(FilterValueKind::Ids, "high", None),
            Ok(json!(["high"]))
        );
        assert_eq!(
            filter_value(FilterValueKind::Bool, "false", None),
            Ok(json!(false))
        );
        assert_eq!(
            filter_value(FilterValueKind::Date, "2026-11-20", None),
            Ok(json!("2026-11-20"))
        );
    }

    #[test]
    fn refusals_say_what_to_enter() {
        let refused = |property_type: PropertyType, values: &[&str]| {
            let kind = kind(property_type);
            let raw = value_from_form(&kind, values);
            assert!(parse_value(&kind, &raw).is_err(), "{values:?} is refused");
            refusal(&kind, &raw)
        };
        assert_eq!(
            refused(PropertyType::Url, &["example.com"]),
            "Enter a link that starts with http:// or https://."
        );
        assert_eq!(
            refused(PropertyType::Date, &["2026-11-22", "2026-11-20"]),
            "The end date is before the start date."
        );
        assert_eq!(
            refused(PropertyType::Date, &["2026-11-20", "2026-11-22T10:00:00Z"]),
            "Give both ends as dates, or both with a time."
        );
        assert_eq!(
            refused(PropertyType::Date, &["soon"]),
            "Enter a date, like 2026-11-20."
        );
        assert_eq!(
            refused(PropertyType::Number, &["twelve"]),
            "Enter a number, like 12 or 0.5."
        );
        assert!(refused(PropertyType::Email, &["nobody"]).starts_with("Enter an email"));
        let long = "a".repeat(10_001);
        assert!(refused(PropertyType::Text, &[&long]).starts_with("Keep it under"));
    }

    #[test]
    fn a_row_form_is_read_whole_or_refused() {
        let property = |name: &str, kind| Property {
            id: Id::now_v7(),
            name: name.to_owned(),
            kind,
            position: 0,
        };
        let hours = property("Hours", PropertyKind::Number(NumberConfig::default()));
        let link = property(
            "Tasks",
            PropertyKind::Relation(RelationConfig::synced(Id::now_v7(), Id::now_v7()).one_way()),
        );
        let title = property("Name", PropertyKind::Title);
        let properties = [title, hours.clone(), link.clone()];
        let target = Id::now_v7();
        let field = |key: String, value: &str| (key, value.to_owned());
        let form = row_form(
            &properties,
            &[
                field("title".into(), "  Write it  "),
                field(format!("p_{}", hours.id), "1.600"),
                field(format!("p_{}", link.id), &target.to_string()),
                field(format!("p_{}", link.id), &target.to_string()),
            ],
            // A German reader's "1.600" is 1600.
            &crate::numbers::NumberStyle {
                decimal: ',',
                group: '.',
                symbol_after: true,
                percent_space: true,
            },
        )
        .unwrap();
        assert_eq!(form.title, "Write it");
        assert_eq!(form.values, vec![(hours.id, Some(json!(1600.0)))]);
        assert_eq!(form.relations, vec![(link.id, vec![target])]);

        let refused = row_form(
            &properties,
            &[field(format!("p_{}", hours.id), "lots")],
            &crate::numbers::NumberStyle::ENGLISH,
        );
        assert_eq!(
            refused,
            Err("Hours: Enter a number, like 12 or 0.5.".to_owned())
        );
        let refused = row_form(
            &properties,
            &[field(format!("p_{}", link.id), "nope")],
            &crate::numbers::NumberStyle::ENGLISH,
        );
        assert!(refused.unwrap_err().starts_with("Tasks: "));
    }
}
