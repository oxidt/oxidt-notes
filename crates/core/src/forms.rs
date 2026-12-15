//! Form views: members who can read a database fill a form of chosen
//! properties, and each answer becomes a new row that they created. There are no public forms.
//! The layout is the view's config (`ViewConfig::form`), so it follows the view edit rules; a
//! submission is a row write, so it also works on a locked database.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{
    Id, MAX_NAME_CHARS, MAX_PROPERTIES, Property, PropertyKind, PropertyType, ViewConfig, ViewType,
    is_computed,
};

const MAX_FORM_TEXT_CHARS: usize = 2_000;
/// The title a form answer may give its new row, in characters.
pub const MAX_TITLE_ANSWER_CHARS: usize = 500;

/// Who may submit: members who can read the database, or nobody.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormAccess {
    #[default]
    Members,
    /// The form shows that it takes no answers; a submission is refused (409).
    Closed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormQuestion {
    /// The title or a property that stores values (not a computed one).
    pub property_id: Id,
    /// Shown instead of the property name. At most 200 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Help text under the question. At most 2,000 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub required: bool,
}

/// A form view's layout. A form view without one starts with the title as its one required
/// question.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormConfig {
    /// In order. Questions of deleted or computed properties, and repeats, are dropped.
    #[serde(default)]
    pub questions: Vec<FormQuestion>,
    /// The heading; absent: the database's title. At most 200 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// At most 2,000 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The submit button; absent: "Submit". At most 200 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submit_label: Option<String>,
    /// The thank-you text after a submission. At most 2,000 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<String>,
    #[serde(default)]
    pub access: FormAccess,
}

/// A property a form can ask for: the title, or one whose values members type. Not computed,
/// related or generated properties, buttons, or files (a files value names files of the row page,
/// which does not exist before the submission).
fn answerable(kind: &PropertyKind) -> bool {
    let property_type = kind.property_type();
    property_type == PropertyType::Title
        || !(property_type.computed()
            || matches!(property_type, PropertyType::UniqueId | PropertyType::Files)
            || is_computed(kind))
}

fn too_long(text: Option<&String>, max: usize) -> bool {
    text.is_some_and(|text| text.chars().count() > max)
}

/// The form part of `ViewConfig::validate`: limits, with the field path.
pub fn check(config: &ViewConfig) -> Result<(), String> {
    let Some(form) = &config.form else {
        return Ok(());
    };
    if form.questions.len() > MAX_PROPERTIES {
        return Err("config.form.questions".to_owned());
    }
    for (index, question) in form.questions.iter().enumerate() {
        if too_long(question.label.as_ref(), MAX_NAME_CHARS) {
            return Err(format!("config.form.questions[{index}].label"));
        }
        if too_long(question.description.as_ref(), MAX_FORM_TEXT_CHARS) {
            return Err(format!("config.form.questions[{index}].description"));
        }
    }
    let fields = [
        ("title", &form.title, MAX_NAME_CHARS),
        ("description", &form.description, MAX_FORM_TEXT_CHARS),
        ("submit_label", &form.submit_label, MAX_NAME_CHARS),
        ("confirmation", &form.confirmation, MAX_FORM_TEXT_CHARS),
    ];
    for (name, text, max) in fields {
        if too_long(text.as_ref(), max) {
            return Err(format!("config.form.{name}"));
        }
    }
    Ok(())
}

/// The form part of `ViewConfig::repair`: only form views keep a form, and a form keeps one
/// question for each answerable property it names.
pub fn repair(config: &mut ViewConfig, view_type: ViewType, properties: &[Property]) {
    if view_type != ViewType::Form {
        config.form = None;
        return;
    }
    let form = config.form.get_or_insert_with(|| FormConfig {
        questions: properties
            .iter()
            .filter(|property| property.kind == PropertyKind::Title)
            .map(|property| FormQuestion {
                property_id: property.id,
                label: None,
                description: None,
                required: true,
            })
            .collect(),
        ..FormConfig::default()
    });
    let kinds: HashMap<Id, &PropertyKind> = properties
        .iter()
        .map(|property| (property.id, &property.kind))
        .collect();
    let mut seen = HashSet::new();
    form.questions.retain(|question| {
        kinds
            .get(&question.property_id)
            .is_some_and(|kind| answerable(kind))
            && seen.insert(question.property_id)
    });
}

pub fn remap(config: &mut ViewConfig, properties: &HashMap<Id, Id>) {
    if let Some(form) = &mut config.form {
        for question in &mut form.questions {
            if let Some(copy) = properties.get(&question.property_id) {
                question.property_id = *copy;
            }
        }
    }
}
