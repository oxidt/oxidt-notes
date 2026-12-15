//! `[[links]]` between pages, databases and rows, as rules an app stores: the syntax and where
//! it counts, which target a link resolves to, and the text shown for a body with its links
//! resolved. The app supplies what can be linked to (only what the reader may see, never
//! anything trashed); a link whose target is missing, trashed or unreadable stays the literal
//! text, so the three look the same.
//!
//! Syntax: `[[Title]]` or `[[id]]`, with an optional label, `[[Title|label]]`. Nothing inside
//! code (fenced, indented or inline), an existing link or image, an autolink or HTML tag is a
//! link, and `\[[` is literal.
//!
//! Resolution: an id names its target, so a link by id survives a rename (completion inserts
//! ids). A title ignores case and surrounding spaces. When several share it, the nearest in
//! the tree wins: the fewest steps from the linking page or row to the target through their
//! closest common parent (a row's parent is its database, top-level items share the root).
//! A tie goes to the oldest, then the lowest id, so the same text always resolves the same.

use std::ops::Range;

use crate::Id;

/// The longest target or label read as a link, in characters.
pub const MAX_TARGET_CHARS: usize = 200;

/// One `[[target]]` or `[[target|label]]` in a body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink<'a> {
    /// Where it is in the text, brackets included.
    pub range: Range<usize>,
    /// An id or a title, trimmed.
    pub target: &'a str,
    pub label: Option<&'a str>,
}

/// What a link can point at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Page,
    Database,
    Row,
}

impl LinkKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Database => "database",
            Self::Row => "row",
        }
    }
}

/// Something a link can point at: a page, a database or a row, with its place in the tree
/// (a row's parent is its database).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linkable {
    pub id: Id,
    pub kind: LinkKind,
    pub title: String,
    pub parent: Option<Id>,
    /// When it was made, in milliseconds: ties go to the oldest.
    pub created_at: i64,
}

/// The `[[links]]` in `text`, in order, outside code, links, images and HTML.
#[must_use]
pub fn scan(text: &str) -> Vec<PageLink<'_>> {
    let mut links = Vec::new();
    for (start, end) in prose(text) {
        scan_inline(text, start, end, &mut links);
    }
    links
}

/// The byte ranges of `text` outside fenced and indented code blocks.
fn prose(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut start = 0;
    let mut offset = 0;
    let mut previous_blank = true;
    let mut in_indented = false;
    let mut after_list = false;
    for line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        let content = line.trim_end_matches(['\n', '\r']);
        let indent = content.len() - content.trim_start_matches(' ').len();
        let trimmed = content.trim_start();
        if let Some((mark, length)) = fence {
            // The closing fence: the same mark, at least as long, nothing after it.
            let run = trimmed.bytes().take_while(|b| *b == mark).count();
            if indent < 4 && run >= length && trimmed[run..].trim().is_empty() {
                fence = None;
                start = offset;
            }
            continue;
        }
        let blank = trimmed.is_empty();
        let mark = trimmed.bytes().next().filter(|b| *b == b'`' || *b == b'~');
        if let Some(mark) = mark
            && indent < 4
        {
            let run = trimmed.bytes().take_while(|b| *b == mark).count();
            // A backtick fence's info string has no backtick.
            if run >= 3 && !(mark == b'`' && trimmed[run..].contains('`')) {
                ranges.push((start, line_start));
                fence = Some((mark, run));
                previous_blank = false;
                in_indented = false;
                continue;
            }
        }
        let indented = !blank && (content.starts_with('\t') || indent >= 4);
        if indented && (in_indented || (previous_blank && !after_list)) {
            if !in_indented {
                ranges.push((start, line_start));
            }
            in_indented = true;
            start = offset;
            previous_blank = false;
            continue;
        }
        if !blank {
            in_indented = false;
            after_list = is_list_item(trimmed) || (after_list && indent >= 2);
        }
        previous_blank = blank;
    }
    if fence.is_none() {
        ranges.push((start, text.len()));
    } else {
        // An unclosed fence runs to the end, as in CommonMark.
    }
    ranges.retain(|(from, to)| from < to);
    ranges
}

fn is_list_item(line: &str) -> bool {
    let bytes = line.as_bytes();
    if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) {
        return matches!(bytes.get(1), Some(b' ' | b'\t') | None);
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    (1..=9).contains(&digits)
        && matches!(bytes.get(digits), Some(b'.' | b')'))
        && matches!(bytes.get(digits + 1), Some(b' ' | b'\t') | None)
}

/// The links in `text[start..end]`, skipping inline code, links, images, autolinks and HTML.
fn scan_inline<'a>(text: &'a str, start: usize, end: usize, links: &mut Vec<PageLink<'a>>) {
    let bytes = text.as_bytes();
    let mut i = start;
    while i < end {
        match bytes[i] {
            b'\\' => i += 2,
            b'`' => {
                let run = bytes[i..end].iter().take_while(|b| **b == b'`').count();
                i = closing_backticks(bytes, i + run, end, run).unwrap_or(i + run);
            }
            b'<' => i = html_end(bytes, i, end).unwrap_or(i + 1),
            b'!' if bytes.get(i + 1) == Some(&b'[') => {
                i = markdown_link_end(bytes, i + 1, end).unwrap_or(i + 2);
            }
            b'[' if bytes.get(i + 1) == Some(&b'[') => {
                // `[[a]](url)` is a Markdown link whose text is `[a]`.
                if let Some(after) = markdown_link_end(bytes, i, end) {
                    i = after;
                } else if let Some(link) = wiki_at(text, i, end) {
                    i = link.range.end;
                    links.push(link);
                } else {
                    i += 1;
                }
            }
            b'[' => i = markdown_link_end(bytes, i, end).unwrap_or(i + 1),
            _ => i += 1,
        }
    }
}

/// After a backtick run of `run` opened before `from`: the end of its closing run.
fn closing_backticks(bytes: &[u8], from: usize, end: usize, run: usize) -> Option<usize> {
    let mut i = from;
    while i < end {
        if bytes[i] == b'`' {
            let here = bytes[i..end].iter().take_while(|b| **b == b'`').count();
            if here == run {
                return Some(i + here);
            }
            i += here;
        } else {
            i += 1;
        }
    }
    None
}

/// An autolink or HTML tag at `i` (`<` then a letter, `/` or `!`, to `>` on the same line).
fn html_end(bytes: &[u8], i: usize, end: usize) -> Option<usize> {
    let next = *bytes.get(i + 1)?;
    if !(next.is_ascii_alphabetic() || next == b'/' || next == b'!') {
        return None;
    }
    let close = bytes[i..end]
        .iter()
        .take_while(|b| **b != b'\n')
        .position(|b| *b == b'>')?;
    Some(i + close + 1)
}

/// A Markdown inline link `[text](url)` starting at `i`: the end of its `)`.
fn markdown_link_end(bytes: &[u8], i: usize, end: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut j = i;
    let close = loop {
        if j >= end {
            return None;
        }
        match bytes[j] {
            b'\\' => j += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break j;
                }
            }
            b'\n' if bytes.get(j + 1) == Some(&b'\n') => return None,
            _ => {}
        }
        j += 1;
    };
    if bytes.get(close + 1) != Some(&b'(') {
        return None;
    }
    let mut depth = 0usize;
    let mut k = close + 1;
    while k < end {
        match bytes[k] {
            b'\\' => k += 1,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k + 1);
                }
            }
            b'\n' => return None,
            _ => {}
        }
        k += 1;
    }
    None
}

/// A `[[target|label]]` at `i`.
fn wiki_at(text: &str, i: usize, end: usize) -> Option<PageLink<'_>> {
    let inner = i + 2;
    let close = text[inner..end].find("]]")? + inner;
    let body = &text[inner..close];
    if body.contains(['[', ']', '\n']) {
        return None;
    }
    let (target, label) = match body.split_once('|') {
        Some((target, label)) => (target.trim(), Some(label.trim()).filter(|l| !l.is_empty())),
        None => (body.trim(), None),
    };
    let fits = |s: &str| s.chars().count() <= MAX_TARGET_CHARS;
    (!target.is_empty() && fits(target) && label.is_none_or(fits)).then(|| PageLink {
        range: i..close + 2,
        target,
        label,
    })
}

/// The target `target` names, as seen from `from` (the page or row the link is in), among
/// `all`: an id names its own; a title the nearest with that title (see the module).
#[must_use]
pub fn resolve<'a>(target: &str, from: Option<Id>, all: &'a [Linkable]) -> Option<&'a Linkable> {
    let target = target.trim();
    if let Ok(id) = target.parse::<Id>() {
        return all.iter().find(|item| item.id == id);
    }
    let key = target.to_lowercase();
    let path = |id: Option<Id>| {
        let mut path = Vec::new();
        let mut at = id;
        while let Some(id) = at {
            if path.contains(&id) || path.len() > 64 {
                break;
            }
            path.push(id);
            at = all.iter().find(|item| item.id == id).and_then(|i| i.parent);
        }
        path
    };
    let here = path(from);
    // Steps from `from` to `item` through their closest common parent (the root counts).
    let distance = |item: &Linkable| {
        let there = path(Some(item.id));
        here.iter()
            .enumerate()
            .find_map(|(up, id)| there.iter().position(|t| t == id).map(|down| up + down))
            .unwrap_or(here.len() + there.len())
    };
    all.iter()
        .filter(|item| item.title.trim().to_lowercase() == key)
        .min_by_key(|item| (distance(item), item.created_at, item.id))
}

/// The pages, databases and rows for `[[` completion: titles containing `query` (ignoring
/// case), those starting with it first, then the shorter, at most `limit`. Untitled ones are
/// left out.
#[must_use]
pub fn suggestions<'a>(query: &str, all: &'a [Linkable], limit: usize) -> Vec<&'a Linkable> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<(bool, usize, &Linkable)> = all
        .iter()
        .filter(|item| !item.title.trim().is_empty())
        .filter_map(|item| {
            let title = item.title.to_lowercase();
            title
                .find(&query)
                .map(|at| (at != 0, item.title.chars().count(), item))
        })
        .collect();
    found.sort_by(|a, b| (a.0, a.1, &a.2.title).cmp(&(b.0, b.1, &b.2.title)));
    found
        .into_iter()
        .take(limit)
        .map(|(_, _, item)| item)
        .collect()
}

/// `text` with each link that resolves written as a Markdown link to `href` of its target,
/// showing its label or the target's current title; the rest, unresolved links included,
/// stays as typed. For showing a
/// body (a version, a preview), never for storing it.
#[must_use]
pub fn shown(
    text: &str,
    from: Option<Id>,
    all: &[Linkable],
    href: impl Fn(&Linkable) -> String,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for link in scan(text) {
        let Some(target) = resolve(link.target, from, all) else {
            continue;
        };
        out.push_str(&text[at..link.range.start]);
        at = link.range.end;
        let words = link.label.unwrap_or(if target.title.trim().is_empty() {
            "Untitled"
        } else {
            target.title.trim()
        });
        out.push('[');
        out.push_str(&escape(words));
        out.push_str("](");
        out.push_str(&href(target).replace([' ', '(', ')'], ""));
        out.push(')');
    }
    out.push_str(&text[at..]);
    out
}

/// Link text with the brackets and backslashes escaped, so it cannot end the link early.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The ids `text` links to, as seen from `from`, each once, in order: for "Linked from".
#[must_use]
pub fn targets(text: &str, from: Option<Id>, all: &[Linkable]) -> Vec<Id> {
    let mut ids = Vec::new();
    for link in scan(text) {
        if let Some(target) = resolve(link.target, from, all)
            && !ids.contains(&target.id)
        {
            ids.push(target.id);
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets_of(text: &str) -> Vec<(&str, Option<&str>)> {
        scan(text).iter().map(|l| (l.target, l.label)).collect()
    }

    #[test]
    fn links_are_titles_or_ids_with_an_optional_label() {
        assert_eq!(
            targets_of("See [[Plan]] and [[ Brief | the brief ]], not [[]] or [[a\nb]]."),
            [("Plan", None), ("Brief", Some("the brief"))]
        );
        assert_eq!(targets_of("[[a [[b]]"), [("b", None)]);
        assert_eq!(targets_of("[[x|]]"), [("x", None)]);
        let long = format!("[[{}]]", "a".repeat(MAX_TARGET_CHARS + 1));
        assert!(scan(&long).is_empty());
        let text = "a [[Plan]] b";
        assert_eq!(&text[scan(text)[0].range.clone()], "[[Plan]]");
    }

    #[test]
    fn code_links_images_and_html_are_not_links() {
        let none = [
            "`[[Plan]]`",
            "`` a `[[Plan]]` b ``",
            "```\n[[Plan]]\n```",
            "~~~md\n[[Plan]]\n~~~",
            "```\n[[Plan]]",
            "para\n\n    [[Plan]]",
            "[see [[Plan]]](https://x.test)",
            "[[Plan]](https://x.test)",
            "![[[Plan]]](a.png)",
            "<a title=\"[[Plan]]\">",
            "\\[[Plan]]",
        ];
        for text in none {
            assert!(scan(text).is_empty(), "{text:?} has no link");
        }
        // Text after code still counts; an indented list continuation is not code.
        assert_eq!(targets_of("```\nx\n```\n[[After]]"), [("After", None)]);
        assert_eq!(targets_of("`a` [[B]] `c`"), [("B", None)]);
        assert_eq!(targets_of("- item\n\n    [[Inside]]"), [("Inside", None)]);
        assert_eq!(targets_of("[text] [[Plan]]"), [("Plan", None)]);
        assert_eq!(targets_of("a < b [[Plan]]"), [("Plan", None)]);
    }

    fn item(id: u128, kind: LinkKind, title: &str, parent: Option<u128>, at: i64) -> Linkable {
        Linkable {
            id: Id::from_u128(id),
            kind,
            title: title.to_owned(),
            parent: parent.map(Id::from_u128),
            created_at: at,
        }
    }

    #[test]
    fn a_title_resolves_to_the_nearest_then_the_oldest() {
        use LinkKind::*;
        // 1 Work ─ 2 Notes (here) ─ 3 Plan
        //        └ 4 Plan
        // 5 Plan (top level), 6 Tasks database ─ 7 row Plan
        let all = [
            item(1, Page, "Work", None, 1),
            item(2, Page, "Notes", Some(1), 2),
            item(3, Page, "Plan", Some(2), 9),
            item(4, Page, "plan", Some(1), 3),
            item(5, Page, "Plan", None, 0),
            item(6, Database, "Tasks", None, 4),
            item(7, Row, "Plan", Some(6), 5),
        ];
        let id = |n: u128| Some(Id::from_u128(n));
        let resolved = |target: &str, from: Option<Id>| resolve(target, from, &all).map(|i| i.id);
        assert_eq!(resolved("Plan", id(2)), id(3), "a child is one step away");
        assert_eq!(
            resolved(" PLAN ", id(1)),
            id(4),
            "case and spaces do not count"
        );
        assert_eq!(
            resolved("Plan", id(7)),
            id(7),
            "a row links to itself first"
        );
        assert_eq!(
            resolved("Plan", id(6)),
            id(7),
            "a database's row is its child"
        );
        // From the top level: 5 (1 step), 4 (2), 7 (2) -> 5.
        assert_eq!(resolved("Plan", None), id(5));
        // Equal distance: the oldest.
        let tie = [
            item(10, Row, "A", Some(6), 7),
            item(11, Row, "A", Some(6), 6),
            all[5].clone(),
        ];
        assert_eq!(resolve("A", None, &tie).map(|i| i.id), id(11));
        // An id names its own; an unknown title or id resolves to nothing.
        assert_eq!(resolved(&Id::from_u128(4).to_string(), id(2)), id(4));
        assert_eq!(resolved("Nothing", id(2)), None);
        assert_eq!(resolved(&Id::from_u128(99).to_string(), id(2)), None);
    }

    #[test]
    fn a_shown_body_links_to_current_titles_and_leaves_the_rest() {
        use LinkKind::*;
        let all = [
            item(1, Page, "Plan *v2*", None, 0),
            item(2, Row, "", None, 0),
        ];
        let plan = Id::from_u128(1);
        let text = format!(
            "[[{plan}]], [[{plan}|our plan]], [[{}]], [[Gone]] and `[[{plan}]]`",
            Id::from_u128(2)
        );
        let out = shown(&text, None, &all, |item| format!("/p/{}", item.id));
        assert_eq!(
            out,
            format!(
                "[Plan *v2*](/p/{plan}), [our plan](/p/{plan}), [Untitled](/p/{}), [[Gone]] and `[[{plan}]]`",
                Id::from_u128(2)
            )
        );
        assert_eq!(targets(&text, None, &all), [plan, Id::from_u128(2)]);
    }

    #[test]
    fn suggestions_start_with_the_query_first() {
        use LinkKind::*;
        let all = [
            item(1, Page, "Project plan", None, 0),
            item(2, Page, "Plan", None, 0),
            item(3, Row, "Planning notes", None, 0),
            item(4, Page, "", None, 0),
            item(5, Page, "Other", None, 0),
        ];
        let titles: Vec<&str> = suggestions("plan", &all, 10)
            .iter()
            .map(|i| i.title.as_str())
            .collect();
        assert_eq!(titles, ["Plan", "Planning notes", "Project plan"]);
        assert_eq!(suggestions("", &all, 2).len(), 2);
    }
}
