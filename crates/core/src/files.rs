//! Files properties. A value lists files that belong to the row itself, as `[{file_id, name}]`.
//! The app checks on a write that each file is one of the row's. A copy of a row (a duplicate,
//! a template fill, a restore) points its value at the copied files.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CellValue, Id};

/// Files in one cell.
pub const MAX_FILES: usize = 20;
const MAX_FILE_NAME_CHARS: usize = 255;

/// A file of a files value: a file that belongs to the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRef {
    pub file_id: Id,
    pub name: String,
}

/// (original page, original file) → (copy page, copy file), as a page duplicate records it.
pub type FileCopies = HashMap<(Id, Id), (Id, Id)>;

pub fn parse(raw: &Value) -> Result<Option<CellValue>, ()> {
    let files: Vec<FileRef> = serde_json::from_value(raw.clone()).map_err(|_| ())?;
    let mut seen = HashSet::new();
    if files.len() > MAX_FILES
        || !files.iter().all(|file| {
            seen.insert(file.file_id)
                && !file.name.is_empty()
                && file.name.chars().count() <= MAX_FILE_NAME_CHARS
        })
    {
        return Err(());
    }
    Ok((!files.is_empty()).then_some(CellValue::Files(files)))
}

/// Points the files values of a copy of `source` at the copied files; a file that was not
/// copied leaves the value.
pub fn remap_values(values: &mut [(Id, Option<CellValue>)], source: Id, copies: &FileCopies) {
    for (_, value) in values {
        if let Some(CellValue::Files(files)) = value {
            remap(files, source, copies);
            if files.is_empty() {
                *value = None;
            }
        }
    }
}

/// [`remap_values`] for a stored `value_json` of `source`, whatever its property type: only a
/// files value has objects with a `file_id`. `None`: the value is now empty.
pub fn remap_stored(value_json: String, source: Id, copies: &FileCopies) -> Option<String> {
    let Ok(mut files) = serde_json::from_str::<Vec<FileRef>>(&value_json) else {
        return Some(value_json);
    };
    remap(&mut files, source, copies);
    (!files.is_empty()).then(|| serde_json::to_string(&files).unwrap_or(value_json))
}

fn remap(files: &mut Vec<FileRef>, source: Id, copies: &FileCopies) {
    files.retain_mut(|file| match copies.get(&(source, file.file_id)) {
        Some((_, copy)) => {
            file.file_id = *copy;
            true
        }
        None => false,
    });
}
