use oxidt_notes_core::{
    Id,
    tree::{Node, NodeKind, ancestors, children},
};
use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::notes_text::t;

/// Where the tree links and posts to. Pages open at `{page_href}{id}`, databases at
/// `{database_href}{id}`; the "…" menu deletes one by posting to that address plus `/delete`. "New page" posts to `new_page`, "New database" to `new_database`,
/// each with the field `parent`: a page id, or empty for the top level.
pub struct TreeLinks<'a> {
    pub page_href: &'a str,
    pub database_href: &'a str,
    pub new_page: &'a str,
    pub new_database: &'a str,
}

/// The sidebar tree of pages and databases, as in Notion. A page with children expands and
/// collapses (`<details>`); `current` and the path to it start open and `current` is highlighted.
/// Each item's "+" (pages only) and "…" show on hover or focus of the item.
/// The "+" beside the heading and beside each page opens a native popover to add a page or a
/// database there. No script.
///
/// Pass every node; `oxidt_notes_core::tree` orders nothing, so pass them in the order to
/// show. A node without a title shows "Untitled".
///
/// `trash`: the app moves a deleted page or database to a trash, so the "…" menu says "Move
/// to trash" and that it can be restored. Without it (the default) the menu says the delete
/// cannot be undone.
///
/// ```ignore
/// let links = TreeLinks { page_href: "/p/", database_href: "/db/", new_page: "/pages", new_database: "/databases" };
/// view! { page_tree(nodes: &nodes, current: Some(page_id), links: &links, trash: true) }
/// ```
#[component]
pub async fn page_tree(
    cx: &Cx,
    nodes: &[Node],
    current: Option<Id>,
    links: &TreeLinks<'_>,
    #[default] trash: bool,
) -> Result<impl View> {
    // The path to the current page, and the page itself, start open.
    let open = current.map_or_else(Vec::new, |id| {
        let mut open = ancestors(nodes, id);
        open.push(id);
        open
    });
    let top: Vec<&Node> = children(nodes, None).collect();
    Ok(view! {
        <nav data-pages="1" aria-label=(t(cx, "Pages")) class="grid gap-1 text-sm">
            <div
                class="flex items-center justify-between ps-2 text-xs text-base-content/50"
            >
                (t(cx, "Pages"))
                add_button(menu: "tree-add-top", parent: None)
            </div>
            add_panel(menu: "tree-add-top", parent: None, links: links)
            if top.is_empty() {
                <p class="px-2 py-1 text-base-content/50">(t(cx, "No pages yet."))</p>
            }
            <ul class="grid gap-px">
                for node in top {
                    tree_node(
                        nodes: nodes,
                        node: node,
                        current: current,
                        open: &open,
                        links: links,
                        trash: trash
                    )
                }
            </ul>
        </nav>
    }
    .boxed())
}

#[component]
async fn tree_node(
    cx: &Cx,
    nodes: &[Node],
    node: &Node,
    current: Option<Id>,
    open: &[Id],
    links: &TreeLinks<'_>,
    trash: bool,
) -> Result<impl View> {
    let inner: Vec<&Node> = children(nodes, Some(node.id)).collect();
    let empty = inner.is_empty();
    let row_class = if current == Some(node.id) {
        "group/node flex items-center gap-0.5 rounded-field bg-base-300/70 pe-1 font-medium"
    } else {
        "group/node flex items-center gap-0.5 rounded-field pe-1 hover:bg-base-300/40"
    };
    let menu = format!("tree-add-{}", node.id);
    let more = format!("tree-more-{}", node.id);
    Ok(view! {
        <li>
            if inner.is_empty() {
                <div class=(row_class)>
                    <span class="w-5 shrink-0"></span>
                    node_link(node: node, links: links)
                    more_button(menu: &more)
                    if node.kind == NodeKind::Page {
                        add_button(menu: &menu, parent: Some(node.id))
                    }
                </div>
            } else {
                <details open=(open.contains(&node.id))>
                    <summary
                        class=(format!(
                            "{row_class} cursor-pointer list-none [&::-webkit-details-marker]:hidden",
                        ))
                    >
                        <span
                            class="relative flex w-5 shrink-0 justify-center text-base-content/50 transition-transform [[open]>summary>&]:rotate-90 [@media(pointer:coarse)]:after:absolute [@media(pointer:coarse)]:after:-inset-x-2.5 [@media(pointer:coarse)]:after:-inset-y-2 [@media(pointer:coarse)]:after:content-['']"
                        >
                            icon(
                                data: oxidt_icons::RIGHT,
                                label: t(cx, "Show or hide pages inside")
                            )
                        </span>
                        node_link(node: node, links: links)
                        more_button(menu: &more)
                        add_button(menu: &menu, parent: Some(node.id))
                    </summary>
                    <ul class="ms-2.5 grid gap-px border-s border-base-300 ps-1.5">
                        for child in inner {
                            tree_node(
                                nodes: nodes,
                                node: child,
                                current: current,
                                open: open,
                                links: links,
                                trash: trash
                            )
                        }
                    </ul>
                </details>
            }
            // Outside the `<details>`: a closed one does not render its content.
            more_panel(
                menu: &more,
                node: node,
                links: links,
                trash: trash,
                empty: empty
            )
            if node.kind == NodeKind::Page {
                add_panel(menu: &menu, parent: Some(node.id), links: links)
            }
        </li>
    }
    .boxed())
}

#[component]
async fn node_link(cx: &Cx, node: &Node, links: &TreeLinks<'_>) -> Result<impl View> {
    let href = match node.kind {
        NodeKind::Page => format!("{}{}", links.page_href, node.id),
        NodeKind::Database => format!("{}{}", links.database_href, node.id),
    };
    Ok(view! {
        <a
            href=(href)
            class="flex min-w-0 flex-1 items-center gap-2 rounded-field py-1.5 [@media(pointer:coarse)]:py-2.5"
        >
            <span class="flex w-4 shrink-0 justify-center opacity-70">
                if let Some(emoji) = &node.icon {
                    (emoji)
                } else if node.kind == NodeKind::Page {
                    icon(data: oxidt_icons::PAGE)
                } else {
                    icon(data: oxidt_icons::DATABASE)
                }
            </span>
            if node.title.is_empty() {
                <span class="truncate opacity-60">(t(cx, "Untitled"))</span>
            } else {
                <span class="truncate">(&node.title)</span>
            }
        </a>
    }
    .boxed())
}

/// The "+" that opens [`add_panel`]. Beside a page it shows on hover where there is one.
#[component]
async fn add_button(cx: &Cx, menu: &str, parent: Option<Id>) -> Result<impl View> {
    let (label, class) = if parent.is_none() {
        (
            t(cx, "Add a page or database"),
            "flex size-6 [@media(pointer:coarse)]:size-10 shrink-0 cursor-pointer items-center justify-center rounded-field text-base-content/50 hover:bg-base-300 hover:text-base-content",
        )
    } else {
        (
            t(cx, "Add a page or database inside"),
            "flex size-6 [@media(pointer:coarse)]:size-10 shrink-0 cursor-pointer items-center justify-center rounded-field text-base-content/50 hover:bg-base-300 hover:text-base-content opacity-0 group-hover/node:opacity-100 group-focus-within/node:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100",
        )
    };
    Ok(view! {
        <button
            type="button"
            popovertarget=(menu)
            style=(format!("anchor-name: --{menu}"))
            aria-label=(&label)
            title=(&label)
            class=(class)
        >
            icon(data: oxidt_icons::ADD)
        </button>
    }
    .boxed())
}

/// The "…" beside an item: shows on hover or focus of the item, always on touch screens.
#[component]
async fn more_button(cx: &Cx, menu: &str) -> Result<impl View> {
    Ok(view! {
        <button
            type="button"
            popovertarget=(menu)
            style=(format!("anchor-name: --{menu}"))
            aria-label=(t(cx, "More actions"))
            title=(t(cx, "More actions"))
            class="flex size-6 [@media(pointer:coarse)]:size-10 shrink-0 cursor-pointer items-center justify-center rounded-field text-base-content/50 opacity-0 hover:bg-base-300 hover:text-base-content group-hover/node:opacity-100 group-focus-within/node:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
        >
            icon(data: oxidt_icons::MORE)
        </button>
    }
    .boxed())
}

/// The item's "…" menu: delete it, after a second click. With `trash` the words say it moves
/// to the app's trash; without, that it is gone for good.
#[component]
async fn more_panel(
    cx: &Cx,
    menu: &str,
    node: &Node,
    links: &TreeLinks<'_>,
    trash: bool,
    empty: bool,
) -> Result<impl View> {
    // A page with nothing inside moves to the trash at once (the app's notice offers Undo);
    // a page with something inside, or a database (its rows are not known here), asks first.
    let at_once = trash && empty && node.kind == NodeKind::Page;
    let (action, label, warning) = match (node.kind, trash) {
        (NodeKind::Page, true) => (
            format!("{}{}/delete", links.page_href, node.id),
            t(cx, "Move to trash"),
            t(
                cx,
                "It moves to the trash with everything inside it. You can restore it from there.",
            ),
        ),
        (NodeKind::Database, true) => (
            format!("{}{}/delete", links.database_href, node.id),
            t(cx, "Move to trash"),
            t(
                cx,
                "It moves to the trash with its rows. You can restore it from there.",
            ),
        ),
        (NodeKind::Page, false) => (
            format!("{}{}/delete", links.page_href, node.id),
            t(cx, "Delete page"),
            t(cx, "Everything inside it goes too. This cannot be undone."),
        ),
        (NodeKind::Database, false) => (
            format!("{}{}/delete", links.database_href, node.id),
            t(cx, "Delete database"),
            t(cx, "All its rows go too. This cannot be undone."),
        ),
    };
    Ok(view! {
        <div
            id=(menu)
            popover="auto"
            style=(format!("position-anchor: --{menu}"))
            class="popover w-56 text-sm font-normal text-base-content"
        >
            if at_once {
                <form method="post" action=(&action)>
                    <button
                        type="submit"
                        class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 text-start hover:bg-base-200"
                    >
                        icon(data: oxidt_icons::TRASH)
                        (&label)
                    </button>
                </form>
            } else {
                <details>
                    // A move to the trash can be undone, so it is not red; a delete for good is.
                    <summary
                        class=(if trash {
                            "flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                        } else {
                            "flex cursor-pointer list-none items-center gap-2 rounded-field px-2 py-1.5 text-error hover:bg-base-200 [&::-webkit-details-marker]:hidden"
                        })
                    >
                        icon(data: oxidt_icons::TRASH)
                        (&label)
                    </summary>
                    <form method="post" action=(&action) class="grid gap-2 px-2 pt-1">
                        <p class="text-xs text-base-content/60">(&warning)</p>
                        <button
                            type="submit"
                            class=(if trash {
                                "btn btn-sm"
                            } else {
                                "btn btn-error btn-sm"
                            })
                        >
                            (&label)
                        </button>
                    </form>
                </details>
            }
        </div>
    }
    .boxed())
}

/// The menu that adds a page or a database under `parent`.
#[component]
async fn add_panel(
    cx: &Cx,
    menu: &str,
    parent: Option<Id>,
    links: &TreeLinks<'_>,
) -> Result<impl View> {
    let parent = parent.map(|id| id.to_string()).unwrap_or_default();
    Ok(view! {
        <div
            id=(menu)
            popover="auto"
            style=(format!("position-anchor: --{menu}"))
            class="popover w-44 text-sm font-normal text-base-content"
        >
            <form method="post" action=(links.new_page)>
                <input type="hidden" name="parent" value=(&parent)>
                <button
                    type="submit"
                    class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200"
                >
                    icon(data: oxidt_icons::PAGE)
                    (t(cx, "Page"))
                </button>
            </form>
            <form method="post" action=(links.new_database)>
                <input type="hidden" name="parent" value=(&parent)>
                <button
                    type="submit"
                    class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 hover:bg-base-200"
                >
                    icon(data: oxidt_icons::DATABASE)
                    (t(cx, "Database"))
                </button>
            </form>
        </div>
    }
    .boxed())
}
