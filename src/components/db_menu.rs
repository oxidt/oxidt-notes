use topcoat::{
    Result,
    context::Cx,
    icon::icon,
    view::{Child, View, ViewExt, component, view},
};

use super::notes_text::t;

/// Keep the native popover and its invoker at both sizes. On phones the menu
/// follows oxidt-ui's sheet layout, with the controls above the safe area.
#[component]
pub async fn db_menu(
    cx: &Cx,
    id: &str,
    label: String,
    class: &str,
    child: Child<'_>,
) -> Result<impl View> {
    let panel = "popover max-h-[min(36rem,80dvh)] overflow-y-auto overscroll-contain text-start text-sm font-normal text-base-content max-sm:inset-x-0 max-sm:top-auto max-sm:bottom-0 max-sm:m-0 max-sm:max-h-[85dvh] max-sm:w-full max-sm:max-w-none max-sm:origin-bottom max-sm:rounded-t-2xl max-sm:rounded-b-none max-sm:px-3 max-sm:pt-0 max-sm:pb-[max(1rem,env(safe-area-inset-bottom))] max-sm:[position-area:none] max-sm:backdrop:bg-black/40 max-sm:[html:has(&:popover-open)]:overflow-hidden max-sm:[html:has(&:popover-open)]:pointer-events-none max-sm:pointer-events-auto max-sm:has-[:popover-open]:pointer-events-none max-sm:[&_:is(summary,label[data-option],a)]:min-h-11 max-sm:[&_:is(.input,.select,.textarea)]:text-base max-sm:[&_:is(.input,.select,.btn)]:min-h-10";
    Ok(view! {
        <div
            id=(id)
            popover="auto"
            role="dialog"
            aria-label=(&label)
            data-db-menu=""
            style=(format!("position-anchor: --{id}"))
            class=(format!("{panel} {class}"))
        >
            <header
                class="sticky top-0 z-10 mb-2 border-b border-base-300 bg-base-100 sm:hidden"
            >
                <div
                    data-sheet-grip=""
                    class="hidden h-6 touch-none cursor-grab place-items-center select-none [[data-js]_&]:grid"
                >
                    <span class="h-1 w-10 rounded-full bg-base-content/25"></span>
                </div>
                <div class="flex items-center justify-between gap-2 pb-1 ps-2">
                    <span class="min-w-0 truncate text-base font-semibold">
                        (&label)
                    </span>
                    <button
                        type="button"
                        aria-label=(t(cx, "Close"))
                        popovertarget=(id)
                        popovertargetaction="hide"
                        class="btn btn-ghost btn-square"
                    >
                        icon(data: oxidt_icons::CLOSE)
                    </button>
                </div>
            </header>
            (child)
        </div>
    }
    .boxed())
}

/// A local search inside a long list of properties. The complete list works without script.
#[component]
pub async fn property_search(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <label class="input input-sm mb-2 hidden w-full [[data-js]_&]:flex">
            icon(data: oxidt_icons::SEARCH)
            <input
                type="search"
                data-filter=""
                aria-label=(t(cx, "Find a property"))
                placeholder=(t(cx, "Find a property"))
                class="min-w-0 grow"
            >
        </label>
        <p
            data-picker-empty=""
            role="status"
            hidden=""
            class="px-2 py-4 text-center text-base-content/60"
        >
            (t(cx, "No matching properties"))
        </p>
    }
    .boxed())
}
