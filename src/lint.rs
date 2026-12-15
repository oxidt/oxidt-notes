//! Checks over the component sources that the compiler cannot make.

use std::fs;

fn components() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> =
        fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/components"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
            .map(|path| {
                (
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    fs::read_to_string(&path).unwrap(),
                )
            })
            .collect();
    files.sort();
    files
}

/// Every component's view is boxed: nested inside a large host shell (Cadence's
/// `workspace_shell`), an unboxed view overflows the stack of a debug build.
#[test]
fn every_component_view_is_boxed() {
    let mut unboxed = Vec::new();
    for (name, source) in components() {
        let views = source.matches("Ok(view! {").count();
        let boxed = source.matches(".boxed())").count();
        if boxed < views {
            unboxed.push(format!("{name}: {views} views, {boxed} boxed"));
        }
    }
    assert!(
        unboxed.is_empty(),
        "unboxed component views:\n{}",
        unboxed.join("\n")
    );
}

/// The bodies of a source's `view! { … }` blocks.
fn view_bodies(source: &str) -> Vec<&str> {
    let mut bodies = Vec::new();
    let bytes = source.as_bytes();
    let mut from = 0;
    while let Some(found) = source[from..].find("view! {") {
        let start = from + found + "view! {".len();
        let (mut depth, mut at) = (1, start);
        while depth > 0 {
            match bytes[at] {
                b'"' => {
                    at += 1;
                    while bytes[at] != b'"' {
                        at += if bytes[at] == b'\\' { 2 } else { 1 };
                    }
                }
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            at += 1;
        }
        bodies.push(&source[start..at - 1]);
        from = at;
    }
    bodies
}

/// The string literals of `text` with their byte ranges.
fn literals(text: &str) -> Vec<(usize, usize, &str)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(b"'\"'") || bytes[at..].starts_with(b"'\\\"'") {
            // A character literal.
            at += if bytes[at + 1] == b'\\' { 4 } else { 3 };
            continue;
        }
        if bytes[at] == b'"' {
            let start = at;
            at += 1;
            while at < bytes.len() && bytes[at] != b'"' {
                at += if bytes[at] == b'\\' { 2 } else { 1 };
            }
            if at >= bytes.len() {
                // Continues on the next line: not read.
                break;
            }
            found.push((start, at + 1, &text[start + 1..at]));
        }
        at += 1;
    }
    found
}

/// Text a person reads: a letter, and not a class list, a path or an identifier.
fn reads_as_words(text: &str) -> bool {
    text.chars().any(char::is_alphabetic)
        && (text.starts_with(|c: char| c.is_uppercase())
            || text.contains(' ') && !text.contains(['-', ':', '[', '/', '=', '{', '$'])
            || text.starts_with('{') && template_words(text))
}

/// A template that starts with a value and has words around it: `"{}: {}, switch"`.
fn template_words(text: &str) -> bool {
    let mut rest = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if depth == 0 => rest.push(c),
            _ => {}
        }
    }
    !rest.contains(['-', '/', '[', '=', '$', '#', '_', '.'])
        && rest
            .split(|c: char| !c.is_alphabetic())
            .any(|word| word.chars().count() >= 3)
}

/// Every text a person can see in a component's view goes through `notes_text::t` (or a
/// `tr` translator handed down to a helper): text
/// nodes, `aria-label`, `title`, `placeholder` and `alt`, and capitalised or multi-word
/// literals anywhere in the source (labels built in helpers, `format!` templates). It cannot
/// tell a single lowercase word shown to people from an identifier, and it does not read
/// strings inside `$(…)` script expressions or `raw!` (those come from `data-labels`).
#[test]
fn every_visible_text_goes_through_the_adapter() {
    let mut bypassing = Vec::new();
    for (name, source) in components() {
        if name == "notes_text.rs" || name == "db_script.rs" {
            continue;
        }
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        // Text nodes and text attributes in views.
        for body in view_bodies(code) {
            for (start, end, text) in literals(body) {
                if !reads_as_words(text) {
                    continue;
                }
                let before = body[..start].trim_end();
                let after = body[end..].trim_start();
                let node = before.ends_with(['>', '}', '{']) && after.starts_with(['<', '}']);
                let attribute = ["aria-label=", "title=", "placeholder=", "alt="]
                    .iter()
                    .any(|attr| before.ends_with(attr));
                if node || attribute {
                    bypassing.push(format!("{name}: \"{text}\""));
                }
            }
        }
        // Words anywhere else: each line holding one must translate it. A table of labels
        // that is translated where it is shown starts after a `// Labels: …` comment and
        // ends at its `];`, the function's closing `}` or a blank line.
        let mut labels = false;
        let mut previous = "";
        for line in code.lines() {
            // A literal on its own line, as the argument of a call broken over lines.
            let argument =
                previous.ends_with("tr(") || previous.ends_with("t(") || previous == "cx,";
            previous = line.trim();
            if argument {
                continue;
            }
            let trimmed = line.trim_start();
            if trimmed.starts_with("// Labels:") {
                labels = true;
            }
            if labels {
                labels = !(trimmed == "];" || line == "}" || trimmed.is_empty());
                continue;
            }
            if trimmed.starts_with("//")
                || trimmed.starts_with("#[")
                || line.contains("t(cx")
                || line.contains("tr(")
            {
                continue;
            }
            for (_, _, text) in literals(line) {
                if reads_as_words(text) && !ALLOWED.contains(&text) {
                    bypassing.push(format!("{name}: \"{text}\""));
                }
            }
        }
    }
    assert!(
        bypassing.is_empty(),
        "visible text not going through notes_text::t ({}):\n{}",
        bypassing.len(),
        bypassing.join("\n")
    );
}

/// Literals that read as words but are not shown: values, keys, ids.
const ALLOWED: &[&str] = &[
    "noopener noreferrer nofollow",
    // The actor an app passes for the reader's own versions (`VersionEntry::actor`).
    "You",
    // A currency code.
    "EUR",
];

/// The `{…}` value names of a template, sorted.
fn placeholders(text: &str) -> Vec<&str> {
    let mut names: Vec<&str> = text
        .split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .collect();
    names.sort_unstable();
    names
}

/// The German catalog (`locales/de/notes.json`) has every text the components pass to `t`
/// as a literal, the script's `LABELS` and every template of `oxidt_notes_core::text`, with
/// the same `{…}` values.
#[test]
fn the_german_catalog_is_complete() {
    let catalog: std::collections::HashMap<String, String> = serde_json::from_str(
        &fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/locales/de/notes.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let mut keys: Vec<String> = oxidt_notes_core::text::templates();
    keys.extend(oxidt_notes_core::numbers::NumberStyle::KEYS.map(str::to_owned));
    // The script's texts reach `t` through `db_script::LABELS`, not as literals.
    keys.extend(crate::components::db_script::LABELS.map(str::to_owned));
    for (_, source) in components() {
        let code = source.split("#[cfg(test)]").next().unwrap_or_default();
        for call in ["t(cx, \"", "tr(\""] {
            for part in code.split(call).skip(1) {
                let end = literals(&format!("\"{part}"))
                    .first()
                    .map(|(_, _, text)| (*text).to_owned());
                if let Some(text) = end {
                    keys.push(text.replace("\\n", "\n").replace("\\\"", "\""));
                }
            }
        }
    }
    let mut problems = Vec::new();
    for key in keys {
        match catalog.get(&key) {
            None => problems.push(format!("missing: {key:?}")),
            Some(german) if placeholders(german) != placeholders(&key) => {
                problems.push(format!("values differ: {key:?} → {german:?}"));
            }
            Some(_) => {}
        }
    }
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "German catalog:\n{}",
        problems.join("\n")
    );
}
