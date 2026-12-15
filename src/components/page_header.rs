use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{View, ViewExt, component, view},
};

use super::notes_text::t;

/// Emoji offered in the icon menu; any other one can be typed.
const EMOJI: [&str; 16] = [
    "📄", "📝", "📚", "📌", "✅", "💡", "🎯", "🚀", "⭐", "🔥", "🗂️", "📅", "💬", "🧪", "🏠", "❤️",
];

/// A page's or database's icon and title, edited in place as in Notion: a large serif title
/// field that saves on Enter, and above it the icon, which opens a native popover of emoji.
/// Without an icon, "Add icon" shows only while the title area is hovered or focused. No
/// script needed; the title form is marked `data-autosave` for a script that saves as you type.
///
/// `emoji` is the current icon. Both forms post to `action`: the title form with the field
/// `title`, the icon menu with `icon` (empty removes it). Check them with `oxidt_notes_core::tree::title` and
/// `tree::icon`. `id` names the popover. With `base` (the `value_tag` of the title) the title
/// form posts it too, so a title changed underneath is not overwritten unseen.
///
/// ```ignore
/// view! { page_header(id: "page", action: "/p/123/title", title: &page.title, emoji: page.icon.as_deref()) }
/// ```
#[component]
pub async fn page_header(
    cx: &Cx,
    id: &str,
    action: &str,
    title: &str,
    emoji: Option<&str>,
    #[default] base: Option<&str>,
) -> Result<impl View> {
    let menu = format!("{id}-icon");
    Ok(view! {
        <div class="group/header grid grid-cols-[minmax(0,1fr)] gap-1">
            <div class="flex min-h-8 items-end">
                if let Some(emoji) = emoji {
                    <button
                        type="button"
                        popovertarget=(&menu)
                        style=(format!("anchor-name: --{menu}"))
                        aria-label=(t(cx, "Change icon"))
                        title=(t(cx, "Change icon"))
                        class="cursor-pointer rounded-field text-5xl leading-tight hover:bg-base-200"
                    >
                        (emoji)
                    </button>
                } else {
                    // Only while the title area is hovered or has focus; always on touch screens.
                    <button
                        type="button"
                        popovertarget=(&menu)
                        style=(format!("anchor-name: --{menu}"))
                        class="btn btn-ghost btn-sm font-normal text-base-content/50 opacity-0 group-hover/header:opacity-100 group-focus-within/header:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100"
                    >
                        icon(data: oxidt_icons::REACTION)
                        (t(cx, "Add icon"))
                    </button>
                }
                <div
                    id=(&menu)
                    popover="auto"
                    style=(format!("position-anchor: --{menu}"))
                    class="popover w-64 text-sm"
                >
                    <form method="post" action=(action) class="grid gap-2">
                        <div class="grid grid-cols-8 gap-0.5">
                            for choice in EMOJI {
                                <button
                                    type="submit"
                                    name="icon"
                                    value=(choice)
                                    aria-label=(t(cx, "Use {choice}").replace(
                                        "{choice}",
                                        choice,
                                    ))
                                    class="cursor-pointer rounded-field p-1 text-xl hover:bg-base-200"
                                >
                                    (choice)
                                </button>
                            }
                        </div>
                    </form>
                    <form
                        method="post"
                        action=(action)
                        class="mt-2 flex gap-2 border-t border-base-300 pt-2"
                    >
                        <input
                            type="text"
                            name="icon"
                            value=(emoji.unwrap_or_default())
                            maxlength="16"
                            placeholder=(t(cx, "Or type an emoji"))
                            aria-label=(t(cx, "Icon"))
                            class="input input-sm min-w-0 flex-1"
                        >
                        <button type="submit" class="btn btn-sm">
                            (t(cx, "Use this icon"))
                        </button>
                    </form>
                    if emoji.is_some() {
                        <form method="post" action=(action) class="mt-1">
                            <input type="hidden" name="icon" value="">
                            <button
                                type="submit"
                                class="flex w-full cursor-pointer items-center gap-2 rounded-field px-2 py-1.5 text-base-content/60 hover:bg-base-200"
                            >
                                icon(data: oxidt_icons::CLOSE)
                                (t(cx, "Remove icon"))
                            </button>
                        </form>
                    }
                </div>
            </div>
            // Enter submits the one field; a script can save as you type (`data-autosave`).
            <form method="post" action=(action) data-autosave="">
                if let Some(base) = base {
                    <input type="hidden" name="base" value=(base)>
                }
                <input
                    type="text"
                    name="title"
                    value=(title)
                    maxlength="200"
                    placeholder=(t(cx, "Untitled"))
                    aria-label=(t(cx, "Title"))
                    class="w-full bg-transparent font-serif text-[2.25rem] leading-[1.15] font-medium outline-none placeholder:text-base-content/25"
                >
            </form>
        </div>
    }
    .boxed())
}
