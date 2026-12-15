//! Pages and databases as one tree, as in Notion: a database is a page with rows, so both sit
//! in the same tree. Only a page holds children. These are the rules for titles, icons, bodies
//! and where a node may go; the app stores the tree itself.

use thiserror::Error;

use crate::Id;

/// Characters in a page or database title.
pub const MAX_TITLE_CHARS: usize = 200;
/// Characters in an icon: enough for one emoji made of several code points.
pub const MAX_ICON_CHARS: usize = 16;
/// Characters in a page's Markdown body.
pub const MAX_BODY_CHARS: usize = 100_000;
/// Levels of nesting; a top-level node is at level 1.
pub const MAX_DEPTH: usize = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeKind {
    Page,
    Database,
}

/// A page or database as the tree sees it.
#[derive(Clone, Debug)]
pub struct Node {
    pub id: Id,
    /// The page it sits under; `None` at the top level.
    pub parent: Option<Id>,
    pub kind: NodeKind,
    pub title: String,
    pub icon: Option<String>,
}

/// Why a title, icon, body or place is refused. The messages are written for people.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum TreeError {
    #[error("A title can have at most {} characters.", MAX_TITLE_CHARS)]
    TitleTooLong,
    #[error("An icon is a single emoji.")]
    BadIcon,
    #[error("The page is too long.")]
    BodyTooLong,
    #[error("That page does not exist.")]
    UnknownParent,
    #[error("Only a page can hold other pages.")]
    NotAPage,
    #[error("A page cannot move into itself or into a page inside it.")]
    Cycle,
    #[error("Pages can nest at most {} levels deep.", MAX_DEPTH)]
    TooDeep,
}

/// A title as stored: trimmed. Empty is allowed; it shows as "Untitled".
pub fn title(raw: &str) -> Result<String, TreeError> {
    let title = raw.trim();
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(TreeError::TitleTooLong);
    }
    Ok(title.to_owned())
}

/// An icon as stored: trimmed, `None` when empty. One emoji, so no spaces, letters or digits.
pub fn icon(raw: &str) -> Result<Option<String>, TreeError> {
    let icon = raw.trim();
    if icon.is_empty() {
        return Ok(None);
    }
    if icon.chars().count() > MAX_ICON_CHARS
        || icon
            .chars()
            .any(|c| c.is_whitespace() || c.is_ascii_alphanumeric())
    {
        return Err(TreeError::BadIcon);
    }
    Ok(Some(icon.to_owned()))
}

/// A body as stored, with line endings made `\n`.
pub fn body(raw: &str) -> Result<String, TreeError> {
    let body = raw.replace("\r\n", "\n");
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(TreeError::BodyTooLong);
    }
    Ok(body)
}

fn find(nodes: &[Node], id: Id) -> Option<&Node> {
    nodes.iter().find(|node| node.id == id)
}

/// The node's level: 1 at the top. A node that is missing counts as level 0. A broken tree
/// that loops stops counting after every node has been seen once.
#[must_use]
pub fn depth(nodes: &[Node], id: Id) -> usize {
    let mut level = 0;
    let mut next = Some(id);
    while let Some(id) = next {
        let Some(node) = find(nodes, id) else { break };
        level += 1;
        if level > nodes.len() {
            break;
        }
        next = node.parent;
    }
    level
}

/// The nodes directly under `parent` (`None`: the top level), in the order given.
pub fn children(nodes: &[Node], parent: Option<Id>) -> impl Iterator<Item = &Node> {
    nodes.iter().filter(move |node| node.parent == parent)
}

/// Every node under `id`, at any level.
#[must_use]
pub fn descendants(nodes: &[Node], id: Id) -> Vec<Id> {
    let mut found = Vec::new();
    let mut queue = vec![id];
    while let Some(at) = queue.pop() {
        for child in children(nodes, Some(at)) {
            if !found.contains(&child.id) && child.id != id {
                found.push(child.id);
                queue.push(child.id);
            }
        }
    }
    found
}

/// The pages above `id`, top level first.
#[must_use]
pub fn ancestors(nodes: &[Node], id: Id) -> Vec<Id> {
    let mut path = Vec::new();
    let mut next = find(nodes, id).and_then(|node| node.parent);
    while let Some(at) = next {
        if path.contains(&at) {
            break;
        }
        path.push(at);
        next = find(nodes, at).and_then(|node| node.parent);
    }
    path.reverse();
    path
}

/// Whether a new node may go under `parent`: it exists, is a page, and is not at the deepest
/// level.
pub fn check_parent(nodes: &[Node], parent: Option<Id>) -> Result<(), TreeError> {
    let Some(parent) = parent else {
        return Ok(());
    };
    let node = find(nodes, parent).ok_or(TreeError::UnknownParent)?;
    if node.kind != NodeKind::Page {
        return Err(TreeError::NotAPage);
    }
    if depth(nodes, parent) + 1 > MAX_DEPTH {
        return Err(TreeError::TooDeep);
    }
    Ok(())
}

/// Whether node `id` and everything under it may move under `parent`: not into itself or
/// into its own subtree, and not deeper than [`MAX_DEPTH`] at its lowest point.
pub fn check_move(nodes: &[Node], id: Id, parent: Option<Id>) -> Result<(), TreeError> {
    let Some(parent) = parent else {
        return Ok(());
    };
    let below = descendants(nodes, id);
    if parent == id || below.contains(&parent) {
        return Err(TreeError::Cycle);
    }
    let node = find(nodes, parent).ok_or(TreeError::UnknownParent)?;
    if node.kind != NodeKind::Page {
        return Err(TreeError::NotAPage);
    }
    // How many levels the moved subtree spans, itself included.
    let own = depth(nodes, id);
    let height = below
        .iter()
        .map(|&child| depth(nodes, child) + 1 - own)
        .max()
        .unwrap_or(1);
    if depth(nodes, parent) + height > MAX_DEPTH {
        return Err(TreeError::TooDeep);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(id: u128, parent: Option<u128>) -> Node {
        Node {
            id: Id::from_u128(id),
            parent: parent.map(Id::from_u128),
            kind: NodeKind::Page,
            title: String::new(),
            icon: None,
        }
    }

    fn id(n: u128) -> Id {
        Id::from_u128(n)
    }

    /// 1 > 2 > 3, 4 at the top, and database 5 under 1.
    fn sample() -> Vec<Node> {
        let mut database = page(5, Some(1));
        database.kind = NodeKind::Database;
        vec![
            page(1, None),
            page(2, Some(1)),
            page(3, Some(2)),
            page(4, None),
            database,
        ]
    }

    #[test]
    fn titles_are_trimmed_and_limited() {
        assert_eq!(title("  Plans  ").unwrap(), "Plans");
        assert_eq!(title("   ").unwrap(), "");
        assert_eq!(title(&"a".repeat(MAX_TITLE_CHARS)).unwrap().len(), 200);
        assert_eq!(
            title(&"a".repeat(MAX_TITLE_CHARS + 1)),
            Err(TreeError::TitleTooLong)
        );
    }

    #[test]
    fn an_icon_is_one_emoji_or_none() {
        assert_eq!(icon(" ").unwrap(), None);
        assert_eq!(icon(" 📚 ").unwrap().as_deref(), Some("📚"));
        // A family emoji is several code points joined.
        assert!(icon("👨‍👩‍👧‍👦").unwrap().is_some());
        assert_eq!(icon("ab"), Err(TreeError::BadIcon));
        assert_eq!(icon("📚 📚"), Err(TreeError::BadIcon));
        assert_eq!(icon(&"📚".repeat(17)), Err(TreeError::BadIcon));
    }

    #[test]
    fn bodies_keep_their_text_within_the_limit() {
        assert_eq!(body("a\r\nb").unwrap(), "a\nb");
        assert!(body(&"x".repeat(MAX_BODY_CHARS)).is_ok());
        assert_eq!(
            body(&"x".repeat(MAX_BODY_CHARS + 1)),
            Err(TreeError::BodyTooLong)
        );
    }

    #[test]
    fn depth_ancestors_and_descendants() {
        let nodes = sample();
        assert_eq!(depth(&nodes, id(1)), 1);
        assert_eq!(depth(&nodes, id(3)), 3);
        assert_eq!(depth(&nodes, id(9)), 0);
        assert_eq!(ancestors(&nodes, id(3)), vec![id(1), id(2)]);
        assert!(ancestors(&nodes, id(4)).is_empty());
        let mut below = descendants(&nodes, id(1));
        below.sort();
        assert_eq!(below, vec![id(2), id(3), id(5)]);
        assert_eq!(children(&nodes, None).count(), 2);
    }

    #[test]
    fn new_nodes_go_under_a_page_that_is_not_too_deep() {
        let mut nodes = sample();
        assert!(check_parent(&nodes, None).is_ok());
        assert!(check_parent(&nodes, Some(id(3))).is_ok());
        assert_eq!(check_parent(&nodes, Some(id(5))), Err(TreeError::NotAPage));
        assert_eq!(
            check_parent(&nodes, Some(id(9))),
            Err(TreeError::UnknownParent)
        );
        // 1 > 2 > 3 > 6 > 7 > 8: level 6 is the deepest.
        nodes.extend([page(6, Some(3)), page(7, Some(6)), page(8, Some(7))]);
        assert!(check_parent(&nodes, Some(id(7))).is_ok());
        assert_eq!(check_parent(&nodes, Some(id(8))), Err(TreeError::TooDeep));
    }

    #[test]
    fn a_page_cannot_move_into_its_own_subtree() {
        let nodes = sample();
        assert_eq!(
            check_move(&nodes, id(1), Some(id(1))),
            Err(TreeError::Cycle)
        );
        assert_eq!(
            check_move(&nodes, id(1), Some(id(2))),
            Err(TreeError::Cycle)
        );
        assert_eq!(
            check_move(&nodes, id(1), Some(id(3))),
            Err(TreeError::Cycle)
        );
        assert!(check_move(&nodes, id(1), Some(id(4))).is_ok());
        assert!(check_move(&nodes, id(3), None).is_ok());
        assert!(check_move(&nodes, id(4), Some(id(3))).is_ok());
        assert_eq!(
            check_move(&nodes, id(4), Some(id(5))),
            Err(TreeError::NotAPage)
        );
    }

    #[test]
    fn a_move_keeps_the_whole_subtree_within_the_depth_limit() {
        // 1 > 2 > 3, and 4 > 10 > 11 > 12 > 13: moving 4 under 3 would put 13 at level 8.
        let mut nodes = sample();
        nodes.extend([
            page(10, Some(4)),
            page(11, Some(10)),
            page(12, Some(11)),
            page(13, Some(12)),
        ]);
        assert_eq!(
            check_move(&nodes, id(4), Some(id(3))),
            Err(TreeError::TooDeep)
        );
        // Under 1, 13 lands at level 6.
        assert!(check_move(&nodes, id(4), Some(id(1))).is_ok());
    }
}
