use oxidt_notes_core::{PropertyType, RollupFunction};
use topcoat::icon::IconData;

// Labels: English keys, translated where they are shown (`notes_text::t`).
/// The types a person can add to a database, with their names, in menu order. People, files,
/// buttons, unique ids and the created and edited properties need app data (members,
/// uploads), so they are left to the app.
pub const ADDABLE_TYPES: [(PropertyType, &str); 13] = [
    (PropertyType::Text, "Text"),
    (PropertyType::Number, "Number"),
    (PropertyType::Select, "Select"),
    (PropertyType::MultiSelect, "Multi-select"),
    (PropertyType::Status, "Status"),
    (PropertyType::Date, "Date"),
    (PropertyType::Checkbox, "Checkbox"),
    (PropertyType::Url, "URL"),
    (PropertyType::Email, "Email"),
    (PropertyType::Phone, "Phone"),
    (PropertyType::Formula, "Formula"),
    (PropertyType::Relation, "Relation"),
    (PropertyType::Rollup, "Rollup"),
];

// Labels: English keys, translated where they are shown (`notes_text::t`).
/// The name of a rollup function, as the add-rollup menu and column menus show it.
pub fn rollup_label(function: RollupFunction) -> &'static str {
    use RollupFunction as F;
    match function {
        F::ShowOriginal => "Show original",
        F::ShowUnique => "Show unique values",
        F::CountAll => "Count all",
        F::CountValues => "Count values",
        F::CountUnique => "Count unique values",
        F::CountEmpty => "Count empty",
        F::CountNotEmpty => "Count not empty",
        F::PercentEmpty => "Percent empty",
        F::PercentNotEmpty => "Percent not empty",
        F::Sum => "Sum",
        F::Average => "Average",
        F::Median => "Median",
        F::Min => "Min",
        F::Max => "Max",
        F::Range => "Range",
        F::EarliestDate => "Earliest date",
        F::LatestDate => "Latest date",
        F::DateRange => "Date range",
        F::Checked => "Checked",
        F::Unchecked => "Unchecked",
        F::PercentChecked => "Percent checked",
        F::PercentUnchecked => "Percent unchecked",
    }
}

// Labels: English keys, translated where they are shown (`notes_text::t`).
/// The name of a property type, as menus and the property editor show it. Every type has its
/// own name: there is no "Other".
pub fn type_label(property_type: PropertyType) -> &'static str {
    match property_type {
        PropertyType::Title => "Title",
        PropertyType::Person => "Person",
        PropertyType::Files => "Files & media",
        PropertyType::UniqueId => "Unique ID",
        PropertyType::CreatedTime => "Created time",
        PropertyType::CreatedBy => "Created by",
        PropertyType::LastEditedTime => "Last edited time",
        PropertyType::LastEditedBy => "Last edited by",
        PropertyType::Button => "Button",
        PropertyType::Reference => "Reference",
        other => ADDABLE_TYPES
            .iter()
            .find(|(addable, _)| *addable == other)
            .map_or("Property", |(_, label)| label),
    }
}

/// Types whose values the app fills in (people, uploads, ids, times, buttons): the property
/// editor names them and says so, and offers only a rename.
pub const fn filled_by_app(property_type: PropertyType) -> bool {
    matches!(
        property_type,
        PropertyType::Person
            | PropertyType::Files
            | PropertyType::UniqueId
            | PropertyType::CreatedTime
            | PropertyType::CreatedBy
            | PropertyType::LastEditedTime
            | PropertyType::LastEditedBy
            | PropertyType::Button
    )
}

/// The Oxidt icon shown before a column name.
pub fn type_icon(property_type: PropertyType) -> IconData {
    match property_type {
        PropertyType::Title => oxidt_icons::TITLE,
        PropertyType::Text => oxidt_icons::TEXT,
        PropertyType::Number => oxidt_icons::NUMBER,
        PropertyType::Select => oxidt_icons::SELECT,
        PropertyType::MultiSelect => oxidt_icons::LIST,
        PropertyType::Status => oxidt_icons::STATUS,
        PropertyType::Date => oxidt_icons::DATE,
        PropertyType::Person | PropertyType::CreatedBy | PropertyType::LastEditedBy => {
            oxidt_icons::PERSON
        }
        PropertyType::Checkbox => oxidt_icons::CHECKED,
        PropertyType::Url => oxidt_icons::LINK,
        PropertyType::Email => oxidt_icons::EMAIL,
        PropertyType::Phone => oxidt_icons::PHONE,
        PropertyType::Formula => oxidt_icons::FORMULA,
        PropertyType::Relation => oxidt_icons::RELATION,
        PropertyType::Rollup => oxidt_icons::SEARCH,
        PropertyType::Files => oxidt_icons::ATTACHMENT,
        PropertyType::UniqueId => oxidt_icons::IDENTITY,
        PropertyType::CreatedTime | PropertyType::LastEditedTime => oxidt_icons::CLOCK,
        PropertyType::Button => oxidt_icons::POINTER,
        PropertyType::Reference => oxidt_icons::REFERENCE,
    }
}
