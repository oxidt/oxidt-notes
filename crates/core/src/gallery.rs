//! Gallery views: the card preview and size, and the preview of each row.

use serde::{Deserialize, Serialize};

use crate::{Property, PropertyKind, ViewConfig};

/// What a gallery card shows above its title.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardPreview {
    None,
    /// The row page's cover.
    Cover,
    /// The first image of the row page's body, else the start of its text.
    #[default]
    Content,
    /// The first image of a `files` property, by its id.
    Files(String),
}

impl CardPreview {
    pub fn is_content(&self) -> bool {
        *self == Self::Content
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CardSize {
    pub fn is_medium(&self) -> bool {
        *self == Self::Medium
    }
}

/// What a gallery card can show of a row page. Sent only when a view of the response is a gallery.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RowPreview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_position: Option<String>,
    /// The first image of the body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// The first 300 characters of the body text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

const fn holds_files(property: &Property) -> bool {
    matches!(property.kind, PropertyKind::Files)
}

/// The gallery part of `ViewConfig::repair`: a files preview whose property is gone or holds no
/// files shows the body instead.
pub fn repair(config: &mut ViewConfig, properties: &[Property]) {
    if let CardPreview::Files(id) = &config.card_preview
        && !properties
            .iter()
            .any(|property| property.id.to_string() == *id && holds_files(property))
    {
        config.card_preview = CardPreview::Content;
    }
}

/// Checks the gallery fields a client sends; errors name the field path.
pub fn check(config: &ViewConfig, properties: &[Property]) -> Result<(), String> {
    if let CardPreview::Files(id) = &config.card_preview {
        let unfit = properties
            .iter()
            .find(|property| property.id.to_string() == *id)
            .is_some_and(|property| !holds_files(property));
        if unfit {
            return Err("config.card_preview".to_owned());
        }
    }
    Ok(())
}
