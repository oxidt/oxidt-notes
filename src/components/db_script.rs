use std::collections::BTreeMap;

use topcoat::{
    Result,
    context::Cx,
    view::{Unescaped, View, ViewExt, component, view},
};

use super::notes_text::t;

/// In-place editing for the database components: render it once per page, at the end of
/// `<body>`. Without it every form still posts and redirects, and each one's Save button
/// shows; once it has started it sets `data-js` on `<html>`, which hides those buttons and
/// shows the find-as-you-type boxes.
///
/// It is an inline script, as oxidt-ui's `modal` is: a Content Security Policy must allow
/// inline scripts (or this script's hash) for it to run. What it does, and the answers it
/// needs from the app's routes, are in the README ("The script and the routes").
///
/// ```ignore
/// view! { <body> … db_script() </body> }
/// ```
#[component]
pub async fn db_script(cx: &Cx) -> Result<impl View> {
    let labels: BTreeMap<&str, String> = LABELS.iter().map(|text| (*text, t(cx, text))).collect();
    let labels = serde_json::to_string(&labels).unwrap_or_default();
    Ok(view! { <script data-labels=(labels)>(Unescaped::new_unchecked(SCRIPT))</script> }.boxed())
}

// Labels: English keys, translated where they are shown (`notes_text::t`).
/// Every text the script shows, by its English: [`db_script`] hands them to it translated
/// in `data-labels`, and the script looks each one up (`say`), falling back to the English.
pub const LABELS: [&str; 13] = [
    "Not saved — retry",
    "Saving…",
    "Saved",
    "Keep theirs",
    "Use mine",
    "Show theirs",
    "Untitled",
    "Saved · the row no longer matches this view",
    "Saved · reload the page to see it",
    "Search failed. Try again.",
    "Not saved: the connection or the server failed. Try again.",
    "Result: {type}",
    "Merged with someone else’s changes",
];

/// The script itself: plain JavaScript, no build step.
pub const SCRIPT: &str = r###"
(() => {
if (window.oxidtNotesScript) return;
window.oxidtNotesScript = true;

// The texts it shows, translated by the app (`data-labels`, keyed by the English).
const labels = JSON.parse(document.currentScript?.dataset.labels || "{}");
const say = (text) => labels[text] ?? text;

// Requests ask for JSON (`Accept: application/json`); a route answers `{}` when it saved, or
// `{"error": "…"}` (still a 200) when it refused the value, and validates exactly as for a
// plain form post, which still redirects.

// A route may answer `{"done": url}` to send the page there (a move to the trash, with its
// notice and Undo).

// A refusal (`?error=`) or a notice (`?notice=`, with `undo=`) shows once: the address loses it, so a reload is clean.
{
    const url = new URL(location.href);
    const notice = url.searchParams.get("notice");
    if (notice) {
        const undo = url.searchParams.get("undo");
        const base = document.body?.dataset.undoBase ?? "/trash";
        const send = () => report("notice", notice, undo ? { undo: `${base}/${undo}/restore` } : {});
        if (document.readyState === "loading") addEventListener("DOMContentLoaded", send, { once: true });
        else setTimeout(send);
    }
    if (url.searchParams.has("error") || url.searchParams.has("notice")) {
        url.searchParams.delete("error");
        url.searchParams.delete("notice");
        url.searchParams.delete("undo");
        history.replaceState(history.state, "", url);
    }
}

// ── A `details[data-remember]` stays as the reader left it (open or closed), per key, in
//    this browser; storage that fails or is missing leaves it as rendered. ──
function remembered(root = document) {
    for (const details of root.querySelectorAll("details[data-remember]")) {
        try {
            const open = localStorage.getItem(details.dataset.remember);
            if (open !== null) details.open = open === "1";
        } catch {}
    }
}
remembered();
document.addEventListener("toggle", event => {
    const details = event.target;
    if (!details.matches?.("details[data-remember]")) return;
    try {
        localStorage.setItem(details.dataset.remember, details.open ? "1" : "0");
    } catch {}
}, true);

// ── Status. Every write reports what happened as one `oxidt-notes-status` event on
//    `document` (cancelable), detail `{state, message, inline, retry, undo}`:
//    - `saving`: a write went out;
//    - `saved`: nothing is running or waiting any more (`message`: more to say, if any);
//    - `refused`: the server refused the value, or a picker's search failed (`message`;
//      `inline` when it shows at the field already);
//    - `conflict`: it changed underneath; the choice shows at the field (`message`);
//    - `failed`: the request failed (`retry()` sends it again);
//    - `notice`: the page opened with a notice (`?notice=`, after a move to the trash and the
//      like), sent once the page's scripts have loaded; `undo` is its Undo address
//      (`?undo=<id>` makes `{undoBase}/<id>/restore`, `data-undo-base` on `<body>`, default
//      `/trash`). The built-in listener does nothing: the page renders the notice itself.
//      Also sent with `merged: true` when a body save took in someone else's changes (the
//      editor shows them); the `saved` after it carries the same words as its `message`.
//    The built-in listener writes it into `#save-status` when the page has one; a host that
//    shows its own feedback (a toast) calls `preventDefault()` and the built-in one stays
//    quiet. ──

let failed = null;
function report(state, message = "", extra = {}) {
    const detail = { state, message: message || "", inline: false, ...extra };
    if (state === "failed") detail.retry = () => failed?.();
    const event = new CustomEvent("oxidt-notes-status", { detail, cancelable: true });
    document.dispatchEvent(event);
    if (!event.defaultPrevented) paint(detail);
}

// The built-in status line: say("Saving…"), "Saved", the refusal, or a retry button.
function paint({ state, message, inline }) {
    const status = document.getElementById("save-status");
    if (!status) return;
    status.style.opacity = "0";
    setTimeout(() => {
        status.replaceChildren();
        if (state === "refused" && message && !inline) {
            const text = document.createElement("span");
            text.className = "text-error";
            text.textContent = message;
            status.append(text);
        } else if (state === "failed") {
            const button = document.createElement("button");
            button.type = "button";
            button.textContent = say("Not saved — retry");
            button.className = "cursor-pointer text-error underline underline-offset-2";
            button.addEventListener("click", () => failed?.());
            status.append(button);
        } else if (state === "saving") {
            status.textContent = say("Saving…");
        } else if (state === "saved") {
            status.textContent = message || say("Saved");
        }
        status.style.opacity = "";
    }, status.textContent ? 120 : 0);
}

// Writes for one cell, field or form go out one at a time, in order. A write that reads
// the form when it goes (`latest`) replaces one still waiting, so the latest state always
// lands without sending every step; separate actions (a click on "Up", then another) queue.
const queues = new Map();
function serial(key, run, latest = true) {
    let queue = queues.get(key);
    if (!queue) {
        queue = { running: false, waiting: [] };
        queues.set(key, queue);
    }
    if (queue.running) {
        if (latest) queue.waiting = [run];
        else queue.waiting.push(run);
        return;
    }
    queue.running = true;
    (async () => {
        try {
            await run();
        } finally {
            queue.running = false;
            const next = queue.waiting.shift();
            if (next) {
                const rest = queue.waiting;
                queue.waiting = [];
                serial(key, next);
                queue.waiting.push(...rest);
            } else {
                queues.delete(key);
            }
        }
    })();
}
const waiting = () => [...queues.values()].some(queue => queue.waiting.length);

let busy = 0;
function begin() {
    busy++;
    report("saving");
}
// `note` replaces "Saved" when there is more to say.
function end(ok, note) {
    busy--;
    if (ok && busy === 0 && !waiting()) report("saved", note);
}

// `form.action` would be a field named "action", so the attribute is read.
const target = form => form.getAttribute("action");

// A refusal is tied to its fields: `aria-invalid` and `aria-describedby` point at the
// message, and go when the value is accepted.
let errorIds = 0;
const fieldsIn = element => element.matches?.("input, select, textarea")
    ? [element]
    : [...element.querySelectorAll("input:not([type=hidden]):not([type=search]), select, textarea")];
function describe(element, slot, refused) {
    if (!element) return;
    if (slot && !slot.id) slot.id = `oxidt-notes-error-${++errorIds}`;
    for (const field of fieldsIn(element)) {
        if (refused && slot) {
            field.setAttribute("aria-invalid", "true");
            field.setAttribute("aria-describedby", slot.id);
        } else {
            field.removeAttribute("aria-invalid");
            if (slot && field.getAttribute("aria-describedby") === slot.id) {
                field.removeAttribute("aria-describedby");
            }
        }
    }
}

async function post(form, submitter, body, keepalive = false) {
    const response = await fetch(target(form), {
        method: "POST",
        body: body ?? new URLSearchParams(new FormData(form, submitter)),
        headers: { Accept: "application/json" },
        keepalive,
    });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    // A redirect means the route did not answer as JSON; count it as saved.
    if (!response.headers.get("content-type")?.includes("json")) return {};
    const answer = await response.json();
    keepBase(form.elements?.namedItem?.("base"), answer);
    return answer;
}

// A field's save names the value its editor showed (`base`, a tag), and is refused when someone
// else changed it meanwhile. A save's answer carries the tag of what is stored now, so one's
// own next save never goes stale. A refusal's tag is held apart (`data-theirs`): only a save
// the person starts after seeing the refusal takes it, and replaces the other change knowingly.
function keepBase(holder, answer) {
    if (!holder || typeof answer.base !== "string") return;
    if (answer.error) {
        holder.dataset.theirs = answer.base;
        return;
    }
    delete holder.dataset.theirs;
    if ("value" in holder) holder.value = answer.base;
    else holder.dataset.base = answer.base;
}
function adoptTheirs(holder) {
    if (!holder?.dataset?.theirs) return;
    if ("value" in holder) holder.value = holder.dataset.theirs;
    else holder.dataset.base = holder.dataset.theirs;
    delete holder.dataset.theirs;
}

// ── A value changed underneath (an answer with `conflict`): say what it is now and offer both
//    choices, "Keep 31 h" and "Use 50". Not an error: neutral, announced as a status and tied
//    to the field. Escape, clicking away or leaving the page keeps theirs; only "Use …" (or a
//    new pick) writes over it. ──
function choices(slot, answer, keep, use) {
    slot.replaceChildren();
    slot.setAttribute("role", "status");
    slot.classList.remove("hidden", "text-error");
    slot.classList.add("text-base-content/80");
    const buttons = document.createElement("span");
    buttons.className = "mt-1.5 flex flex-wrap gap-1";
    choiceButtons(buttons, answer, keep, use);
    slot.append(document.createTextNode(answer.error), buttons);
}
// Keeping theirs is the default (primary, first); replacing it is the deliberate act (ghost).
// The words come from the server (`oxidt_notes_core::conflict`).
function choiceButtons(holder, answer, keep, use) {
    const choice = (label, className, action) => {
        const button = document.createElement("button");
        button.type = "button";
        button.dataset.choice = "";
        button.textContent = label;
        button.className = className;
        button.addEventListener("click", action);
        holder.append(button);
    };
    choice(answer.keep ?? say("Keep theirs"), "btn btn-xs btn-primary", keep);
    choice(answer.replace ?? say("Use mine"), "btn btn-xs btn-ghost", use);
}
function plain(slot) {
    if (!slot) return;
    slot.removeAttribute("role");
    slot.classList.remove("text-base-content/80");
    slot.classList.add("text-error");
}
// The field names the conflict (`aria-describedby`); it is not invalid.
function tieTo(form, slot) {
    if (!slot) return;
    if (!slot.id) slot.id = `oxidt-notes-error-${++errorIds}`;
    for (const field of fieldsIn(form)) field.setAttribute("aria-describedby", slot.id);
}

// ── The view: after a change, the view's bar (`[data-view-bar]`) and body
//    (`[data-view-body]`) are swapped for what the server renders now, so filters, sorts
//    and the toolbar's rules are right. Focus and sideways scroll are kept. ──

// Search is temporary. Replace the URL so reload and row links keep the query without
// creating a history entry for every keystroke.
let searchTimer;
function searchRows(field, delay) {
    clearTimeout(searchTimer);
    const url = new URL(location.href);
    if (field.value.trim()) url.searchParams.set("search", field.value);
    else url.searchParams.delete("search");
    history.replaceState(history.state, "", url);
    searchTimer = setTimeout(async () => {
        try {
            await refreshView();
        } catch {
            if (location.href === url.href) searchFailed();
        }
    }, delay);
}
// Said above the rows, which are still the previous ones; the next refresh swaps it out.
function searchFailed() {
    const body = document.querySelector("[data-view-body]");
    if (!body || body.querySelector("[data-search-error]")) return;
    const error = document.createElement("p");
    error.className = "py-2 text-sm text-error";
    error.dataset.searchError = "";
    error.setAttribute("role", "alert");
    error.textContent = say("Search failed. Try again.");
    body.prepend(error);
}
const rowSearch = "form[data-row-search] input[type=search]";
document.addEventListener("input", event => {
    if (event.target.matches(rowSearch) && !event.isComposing) searchRows(event.target, 150);
});
// Chrome sends no `input` after a composition (an accent, an IME) is committed.
document.addEventListener("compositionend", event => {
    if (event.target.matches?.(rowSearch)) searchRows(event.target, 150);
});
// The search field is not swapped under a composition; its end searches again.
const composingSearch = () => composing && !!document.activeElement?.matches(rowSearch);
document.addEventListener("submit", event => {
    if (!event.target.matches("form[data-row-search]")) return;
    event.preventDefault();
    searchRows(event.target.querySelector("input[type=search]"), 0);
});
document.addEventListener("click", event => {
    if (!event.target.closest("[data-clear-search]")) return;
    const field = document.querySelector(rowSearch);
    if (!field) return;
    event.preventDefault();
    field.value = "";
    field.focus();
    searchRows(field, 0);
});

async function fetchPage(url) {
    const response = await fetch(url, { headers: { Accept: "text/html" } });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    return new DOMParser().parseFromString(await response.text(), "text/html");
}

// Shows a save that went through, and answers what to say beside "Saved", if anything. A
// refresh that fails here is not a failed save: sending the write again could add it twice.
async function showSaved(refresh) {
    try {
        if ((await refresh()) === false) return say("Saved · the row no longer matches this view");
    } catch {
        return say("Saved · reload the page to see it");
    }
}

async function refreshView(row, keep) {
    // `keep`: a new row stays in the view while its title is written, even if the filter
    // hides it; the next refresh decides by the filter again.
    const href = location.href;
    const url = new URL(href);
    if (keep) url.searchParams.set("keep", keep);
    const seen = widths;
    const fresh = await fetchPage(url);
    // A previous search can finish after a newer one.
    if (href !== location.href || composingSearch() || held(seen)) return true;
    swapView(fresh);
    // The edited row is gone: it no longer matches the view's filter.
    return !row || !!document.getElementById(row);
}

function swapView(fresh) {
    const focused = document.activeElement;
    const focusKey = focused?.getAttribute?.("popovertarget")
        ?? (focused?.id ? `#${CSS.escape(focused.id)}` : null);
    // A card moved to another column gets new ids; it is found again by its row.
    const card = focused?.closest?.("[data-card]")?.dataset.card;
    // A cell with no editor (a tick box, a computed value) is found by its place in the row.
    const cell = focused?.closest?.("[data-grid] tr[id] > td");
    const scroll = [...document.querySelectorAll("[data-view-body] .overflow-x-auto")]
        .map(element => element.scrollLeft);
    for (const selector of ["[data-view-bar]", "[data-view-body]"]) {
        const next = fresh.querySelector(selector);
        const current = document.querySelector(selector);
        if (next && current) current.replaceWith(document.importNode(next, true));
    }
    document.querySelectorAll("[data-view-body] .overflow-x-auto")
        .forEach((element, at) => { element.scrollLeft = scroll[at] ?? 0; });
    pinHeads();
    remembered(document.querySelector("[data-view-body]") ?? document);
    const again = focusKey
        && (document.querySelector(`[popovertarget="${CSS.escape(focusKey)}"]`)
            ?? (focusKey.startsWith("#") ? document.querySelector(focusKey) : null));
    // Without scrolling to it: the view keeps where the reader had scrolled it.
    if (again) {
        again.focus({ preventScroll: true });
        if (again.matches(rowSearch)) {
            again.setSelectionRange(focused.selectionStart, focused.selectionEnd);
        }
    } else if (card) {
        document.querySelector(`[data-card="${CSS.escape(card)}"] button[popovertarget]`)
            ?.focus({ preventScroll: true });
    } else if (cell) {
        gridStop(document.getElementById(cell.parentElement.id)?.cells[cell.cellIndex])
            ?.focus({ preventScroll: true });
    }
}

// ── An agent changed something on this page (`oxidt-notes-changed`, sent by `db_webmcp`
//    after a tool answers): show the page as it is now, as after one's own change. The view
//    is swapped in; titles and bodies follow unless the reader is typing in them. If what
//    the page shows is gone (moved to the trash), the page loads again. ──

let agentRefresh = null;
document.addEventListener("oxidt-notes-changed", () => {
    clearTimeout(agentRefresh);
    agentRefresh = setTimeout(async () => {
        const seen = widths;
        const href = location.href;
        const response = await fetch(href, { headers: { Accept: "text/html" } });
        if (!response.ok) {
            // A server that is down for a moment does not take the page with it.
            if (response.status < 500) location.reload();
            return;
        }
        const html = await response.text();
        if (href !== location.href || composingSearch() || held(seen)) return;
        const fresh = new DOMParser().parseFromString(html, "text/html");
        swapView(fresh);
        // The sidebar's page tree (`page_tree`) names what was renamed.
        const tree = fresh.querySelector("nav[data-pages]");
        if (tree) document.querySelector("nav[data-pages]")?.replaceWith(document.importNode(tree, true));
        for (const form of document.querySelectorAll("form[data-autosave]")) {
            if (form.contains(document.activeElement) || form.dataset.conflict) continue;
            const next = [...fresh.querySelectorAll("form[data-autosave]")]
                .find(other => other.getAttribute("action") === form.getAttribute("action"));
            if (!next) continue;
            for (const field of form.querySelectorAll("input[name]:not([type=hidden]), textarea[name], input[name=base]")) {
                const other = next.querySelector(`[name="${CSS.escape(field.name)}"]`);
                if (other && field.value !== other.value) field.value = other.value;
            }
            const textarea = bodyOf(form);
            if (textarea) form.baseText = textarea.value;
        }
        remembered(document);
    }, 150);
});

// ── Titles, names and the page body (`form[data-autosave]`): save 800 ms after the last
//    change, on leaving the field, on Enter and before the page goes away. ──

const timers = new Map();
function autosave(form, keepalive = false) {
    clearTimeout(timers.get(form));
    timers.delete(form);
    // While a conflict waits for a choice, nothing saves on its own.
    if (form.dataset.conflict) return;
    serial(form, async () => {
        begin();
        let ok = false;
        let note;
        try {
            // A body also sends the text it started from, so a stale save can be merged.
            const textarea = bodyOf(form);
            const sent = textarea?.value;
            const shown = form.elements.namedItem?.("base")?.value;
            let body;
            if (textarea) {
                body = new URLSearchParams(new FormData(form));
                body.set("base_text", baseTextOf(form, textarea));
            }
            const result = await post(form, null, body, keepalive);
            if (result.conflict) {
                report("conflict", result.error, { inline: true });
                conflictAfter(form, result);
            } else if (result.error) {
                report("refused", result.error);
            } else {
                ok = true;
                if (textarea && typeof result.merged === "string") {
                    if (takeMerged(textarea, sent, result.merged)) {
                        form.baseText = result.merged;
                        note = say("Merged with someone else’s changes");
                        report("notice", note, { merged: true });
                    } else {
                        // Typed over the same stretch since: the next save merges again on
                        // the server, from what this one sent (still stale, by design).
                        form.elements.namedItem("base").value = shown;
                        form.baseText = sent;
                    }
                } else if (textarea) {
                    form.baseText = sent;
                }
                renamed(form);
                // A column renamed in its menu: the toolbar's rules name it too.
                const menu = form.dataset.label && form.closest("[popover]");
                if (menu) menusChanged.add(menu);
            }
        } catch {
            failed = () => autosave(form);
            report("failed");
        } finally {
            end(ok, note);
        }
    });
}

// ── Merging a body. A body's form (`form[data-autosave]` with a textarea and `base`) sends
//    `base_text`, the text its last save left (or the page loaded) with. When someone else
//    changed other lines meanwhile, the server stores both and answers `merged`. The editor
//    then takes their stretch in place (`applyRemote`, oxidt-markdown-editor 0.7.1), keeping
//    the caret, the person's undo history and anything typed since the save went out; if that
//    typing overlaps their stretch, or the editor cannot take it now (an IME composition),
//    nothing changes here and the next save merges on the server. ──

const bodyOf = form => form.elements.namedItem?.("base") ? form.querySelector("textarea") : null;
function baseTextOf(form, textarea) {
    form.baseText ??= textarea.defaultValue;
    return form.baseText;
}
// The stretch of `before` that `after` replaces: what lies between their common start and end.
function stretch(before, after) {
    const most = Math.min(before.length, after.length);
    let from = 0;
    while (from < most && before[from] === after[from]) from++;
    let end = 0;
    while (end < most - from && before[before.length - 1 - end] === after[after.length - 1 - end]) end++;
    return { from, to: before.length - end, text: after.slice(from, after.length - end) };
}
// An IME composition in progress is never swapped under (the fallback below).
let composing = false;
document.addEventListener("compositionstart", () => { composing = true; }, true);
document.addEventListener("compositionend", () => { composing = false; }, true);
function takeMerged(textarea, sent, merged) {
    const now = textarea.value;
    const theirs = stretch(sent, merged);
    let [from, to] = [theirs.from, theirs.to];
    if (now !== sent) {
        const mine = stretch(sent, now);
        if (mine.to < theirs.from) {
            const shift = mine.text.length - (mine.to - mine.from);
            from += shift;
            to += shift;
        } else if (theirs.to >= mine.from) {
            return false;
        }
    }
    const host = textarea.closest("oxidt-markdown-editor");
    const editor = host?.editor;
    // oxidt-markdown-editor 0.7.1: their stretch goes in without an undo step, the caret and
    // the person's undo history mapped through it, without focus and without an `input`
    // event. `false` (composing, offsets gone) leaves the next save to merge again.
    if (editor?.applyRemote) {
        const changes = lineChanges(now, from, to, theirs.text);
        return changes.length === 0 || editor.applyRemote(changes);
    }
    return takeMergedBefore071(textarea, host, editor, now, from, to, theirs.text);
}
// Their stretch as separate line changes, so the unchanged lines between them, and a caret
// in one, stay put (`applyRemote` moves a caret inside a replaced range to its end). A very
// large stretch stays one change.
function lineChanges(now, from, to, text) {
    const lines = part => part.match(/[^\n]*\n|[^\n]+$/g) ?? [];
    const [old, mine] = [lines(now.slice(from, to)), lines(text)];
    const [n, m] = [old.length, mine.length];
    if (n * m > 250000) return [{ from, to, text }];
    // `common[i][j]`: how many lines `old` from i and `mine` from j have in common, in order.
    const common = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
    for (let i = n - 1; i >= 0; i--) {
        for (let j = m - 1; j >= 0; j--) {
            common[i][j] = old[i] === mine[j]
                ? common[i + 1][j + 1] + 1
                : Math.max(common[i + 1][j], common[i][j + 1]);
        }
    }
    const changes = [];
    let [i, j, at, open] = [0, 0, from, null];
    while (i < n || j < m) {
        if (i < n && j < m && old[i] === mine[j]) {
            if (open) changes.push(open);
            open = null;
            at += old[i++].length;
            j++;
        } else if (j < m && (i === n || common[i][j + 1] >= common[i + 1][j])) {
            open ??= { from: at, to: at, text: "" };
            open.text += mine[j++];
        } else {
            open ??= { from: at, to: at, text: "" };
            at += old[i++].length;
            open.to = at;
        }
    }
    if (open) changes.push(open);
    return changes;
}
// An older editor (or none yet): `replace` is an undo step and moves the caret, so the caret
// is put back after it and the `input` it sends is not saved again (`merging`).
let merging = false;
function takeMergedBefore071(textarea, host, editor, now, from, to, text) {
    if (composing) return false;
    const next = now.slice(0, from) + text + now.slice(to);
    merging = true;
    try {
        if (editor && host.contains(document.activeElement)) {
            const caret = caretAfter(now, next, textarea.selectionEnd, from, to, text.length);
            if (editor.replace) {
                if (!editor.replace(from, to, text)) return false;
                editor.replace(caret, caret, "");
            } else {
                // 0.6 has no `replace`: the value setter swaps the text without an `input`
                // event, and an empty `insert` puts the caret back.
                textarea.value = next;
                editor.insert(caret, "");
            }
        } else {
            textarea.value = next;
        }
    } finally {
        merging = false;
    }
    return true;
}
// Where the caret goes once [from, to) of `now` became `length` characters: it stays before
// the stretch, moves with the text after it, and inside it finds its line again.
function caretAfter(now, next, caret, from, to, length) {
    if (caret <= from) return caret;
    if (caret >= to) return caret + length - (to - from);
    const start = now.lastIndexOf("\n", caret - 1) + 1;
    const end = now.indexOf("\n", caret);
    const line = now.slice(start, end < 0 ? now.length : end);
    const found = line ? next.indexOf(line, Math.max(0, from - line.length)) : -1;
    return found >= 0 && found <= from + length ? found + caret - start : from + length;
}

// The place for a form's conflict choices (`[data-conflict-note]`): under it, or above it for a
// body, where the reader is.
function noteAfter(form, className, above = false) {
    const next = above ? form.previousElementSibling : form.nextElementSibling;
    let slot = next?.matches?.("[data-conflict-note]") ? next : null;
    if (!slot) {
        slot = document.createElement("p");
        slot.dataset.conflictNote = "";
        slot.className = className;
        if (above) form.before(slot);
        else form.after(slot);
    }
    return slot;
}

// A title's or a body's conflict, shown under its form. Keeping theirs puts their title in the
// field; a body is reloaded, since the editor holds only the person's own text.
function conflictAfter(form, answer) {
    form.dataset.conflict = "1";
    const base = form.elements.namedItem?.("base");
    const textarea = form.querySelector("textarea");
    if (textarea) {
        bodyConflict(form, answer, base, textarea);
        return;
    }
    const slot = noteAfter(form, "mt-1 text-sm");
    const input = form.querySelector("input:not([type=hidden])");
    choices(slot, answer, () => {
        clearTimeout(timers.get(form));
        timers.delete(form);
        adoptTheirs(base);
        delete form.dataset.conflict;
        if (input && typeof answer.theirs === "string") input.value = answer.theirs;
        slot.remove();
        renamed(form);
    }, () => {
        adoptTheirs(base);
        delete form.dataset.conflict;
        slot.remove();
        autosave(form);
    });
    tieTo(form, slot);
}

// A body's conflict floats at the foot of the window (top layer), so the text being typed
// does not move. Their version can be read before choosing.
function bodyConflict(form, answer, base, textarea) {
    document.querySelector("[data-body-conflict]")?.remove();
    const box = document.createElement("div");
    box.dataset.bodyConflict = "";
    box.id = `oxidt-notes-error-${++errorIds}`;
    box.setAttribute("popover", "manual");
    box.setAttribute("role", "status");
    box.className = "popover m-0 inset-auto bottom-4 left-4 right-4 mx-auto grid w-auto max-w-xl gap-2 p-3 text-sm";
    const line = document.createElement("p");
    line.textContent = answer.error;
    const details = document.createElement("details");
    const summary = document.createElement("summary");
    summary.className = "cursor-pointer text-base-content/70";
    summary.textContent = say("Show theirs");
    const theirs = document.createElement("pre");
    theirs.className = "mt-1 max-h-60 overflow-auto rounded-field bg-base-200 p-2 font-sans text-xs whitespace-pre-wrap";
    theirs.textContent = answer.theirs ?? "";
    details.append(summary, theirs);
    const buttons = document.createElement("div");
    buttons.className = "flex flex-wrap items-center gap-1";
    const close = () => {
        box.hidePopover?.();
        box.remove();
        textarea.removeAttribute("aria-describedby");
    };
    // The losing text is kept as a conflict copy in the history, so neither choice loses
    // writing: keeping theirs is the default again, as for a field.
    choiceButtons(buttons, answer, () => {
        clearTimeout(timers.get(form));
        timers.delete(form);
        close();
        location.reload();
    }, () => {
        adoptTheirs(base);
        // Mine replaces theirs knowingly: theirs is what this save starts from.
        if (typeof answer.theirs === "string") form.baseText = answer.theirs;
        delete form.dataset.conflict;
        close();
        autosave(form);
    });
    box.append(line, details, buttons);
    // Right after the body in the page, so Tab from the text reaches the choices; the top
    // layer shows it at the foot of the window wherever it sits.
    form.after(box);
    box.showPopover?.();
    textarea.setAttribute("aria-describedby", box.id);
}

// The sidebar shows the new title, and a column header its new name, without a reload.
function renamed(form) {
    const header = form.dataset.label && document.getElementById(form.dataset.label);
    if (header && form.elements.name) header.textContent = form.elements.name.value.trim();
    const title = form.elements.title;
    if (!title) return;
    const link = document.querySelector(`nav[data-pages] a[href="${location.pathname}"]`);
    const label = link?.querySelector(".truncate");
    if (label) label.textContent = title.value.trim() || say("Untitled");
}

document.addEventListener("input", event => {
    const form = event.target.closest?.("form[data-autosave]");
    // Their changes, merged in, are already stored.
    if (!form || merging) return;
    clearTimeout(timers.get(form));
    timers.set(form, setTimeout(() => autosave(form), 800));
});
document.addEventListener("focusout", event => {
    const form = event.target.closest?.("form[data-autosave]");
    if (form && !form.contains(event.relatedTarget) && timers.has(form)) autosave(form);
});
document.addEventListener("submit", event => {
    const form = event.target.closest?.("form[data-autosave]");
    if (!form) return;
    event.preventDefault();
    autosave(form);
});
function flushAll() {
    for (const form of [...timers.keys()]) autosave(form, true);
    for (const field of [...dirtyFields]) {
        dirtyFields.delete(field);
        sendField(field, true);
    }
}
addEventListener("pagehide", flushAll);
document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") flushAll();
});

// ── Cells (`form[data-cell]`). Text-like editors save when they close (leaving the cell, or
//    Enter); Escape cancels. Picks save at once; a multi-pick stays open, and the view catches
//    up when it closes, so a row that stops matching stays while you work in it. A refusal
//    reopens the editor with the reason in `[data-cell-error]`; so does a failed request,
//    keeping what was typed. ──

const cancelled = new WeakSet();
const refreshOnClose = new WeakSet();

function changed(form) {
    return [...form.elements].some(field =>
        field.type === "checkbox" || field.type === "radio"
            ? field.checked !== field.defaultChecked
            : "defaultValue" in field && field.type !== "hidden" && field.type !== "submit"
              && field.value !== field.defaultValue);
}

function saveCell(form, submitter) {
    serial(target(form), () => sendCell(form, submitter));
}

// The other person's value stays: the editor closes, the view shows it.
function keepTheirs(form) {
    delete form.dataset.conflict;
    form.conflictMine = undefined;
    adoptTheirs(form.elements.namedItem?.("base"));
    const slot = form.querySelector("[data-cell-error]");
    slot?.classList.add("hidden");
    plain(slot);
    describe(form, slot, false);
    if (form.nextElementSibling?.matches?.("[data-conflict-note]")) form.nextElementSibling.remove();
    cancelled.add(form);
    const popover = form.closest("[popover]");
    if (popover?.matches(":popover-open")) popover.hidePopover();
    else cancelled.delete(form);
    refreshView(form.closest("tr[id]")?.id);
}
// Mine replaces theirs, on purpose.
function useMine(form) {
    delete form.dataset.conflict;
    if (form.nextElementSibling?.matches?.("[data-conflict-note]")) form.nextElementSibling.remove();
    adoptTheirs(form.elements.namedItem?.("base"));
    const submitter = form.conflictMine;
    form.conflictMine = undefined;
    saveCell(form, submitter);
}
// A new pick while a conflict shows is a choice too.
function picked(form) {
    if (!form.dataset.conflict) return;
    delete form.dataset.conflict;
    adoptTheirs(form.elements.namedItem?.("base"));
}

async function sendCell(form, submitter) {
    const popover = form.closest("[popover]");
    const row = form.closest("tr[id]")?.id;
    begin();
    let ok = false;
    let note;
    try {
        const result = await post(form, submitter);
        const slot = form.querySelector("[data-cell-error]");
        if (result.conflict) {
            report("conflict", result.error, { inline: true });
            form.dataset.conflict = "1";
            form.conflictMine = submitter;
            const typed = form.querySelector("input:not([type=hidden])");
            // A toggle has no editor: its choices show under it.
            const place = slot ?? noteAfter(form, "px-2 pb-2 text-xs");
            choices(place, result, () => keepTheirs(form), () => useMine(form));
            tieTo(form, slot);
            if (popover && !popover.matches(":popover-open")) popover.showPopover();
            (typed ?? form.querySelector("[data-choice]"))?.focus();
            return;
        }
        plain(slot);
        if (result.error) {
            report("refused", result.error, { inline: !!slot });
            if (slot) {
                slot.textContent = result.error;
                slot.classList.remove("hidden");
            }
            describe(form, slot, true);
            if (popover && !popover.matches(":popover-open")) popover.showPopover();
            form.querySelector("input:not([type=hidden]), select")?.focus();
            return;
        }
        ok = true;
        slot?.classList.add("hidden");
        describe(form, slot, false);
        if (popover?.matches(":popover-open") && form.dataset.cell === "pick"
            && form.querySelector("input[type=checkbox]")) {
            refreshOnClose.add(popover);
            return;
        }
        popover?.hidePopover();
        note = await showSaved(() => refreshView(row));
    } catch {
        failed = () => saveCell(form, submitter);
        report("failed");
        // What was typed stays in sight: the editor reopens with it, as for a refusal.
        const slot = form.querySelector("[data-cell-error]");
        if (slot) {
            slot.textContent = say("Not saved: the connection or the server failed. Try again.");
            slot.classList.remove("hidden");
        }
        if (popover && !popover.matches(":popover-open") && form.dataset.cell === "text") {
            popover.showPopover();
            form.querySelector("input:not([type=hidden]), select")?.focus();
        }
    } finally {
        end(ok, note);
    }
}

document.addEventListener("submit", event => {
    const form = event.target.closest("form[data-cell]");
    if (!form) return;
    event.preventDefault();
    const popover = form.closest("[popover]");
    // A text editor saves as it closes.
    if (form.dataset.cell === "text" && popover?.matches(":popover-open")) {
        popover.hidePopover();
    } else {
        picked(form);
        saveCell(form, event.submitter);
    }
});

document.addEventListener("change", event => {
    const form = event.target.closest("form[data-cell='pick']");
    if (form && ["checkbox", "radio"].includes(event.target.type)) {
        picked(form);
        saveCell(form);
    }
});

document.addEventListener("keydown", event => {
    const form = event.target.closest?.("form[data-cell]");
    if (!form) return;
    if (event.key === "Escape") {
        cancelled.add(form);
    } else if (event.key === "Enter" && form.dataset.conflict && event.target.tagName === "INPUT") {
        // Enter is not a choice: nothing happens; the choices are the next Tab stops.
        event.preventDefault();
        event.stopPropagation();
    } else if (event.key === "Enter" && form.dataset.cell === "text" && event.target.tagName === "INPUT") {
        event.preventDefault();
        form.closest("[popover]")?.hidePopover();
    }
}, true);

// Typing after Escape is a new edit: the Escape may have ended a composition or closed a date
// picker instead of the editor, or the editor was open again before its `toggle` came.
document.addEventListener("input", event => {
    cancelled.delete(event.target.closest?.("form[data-cell]"));
}, true);

document.addEventListener("toggle", event => {
    const popover = event.target;
    // Popovers only: a `<details>` holding cells (more properties) toggles too.
    if (!popover.hasAttribute?.("popover")) return;
    const form = popover.querySelector?.("form[data-cell]");
    if (!form || event.newState === "open") return;
    // Closed without a choice: theirs stays.
    if (form.dataset.conflict) {
        keepTheirs(form);
        return;
    }
    if (cancelled.has(form)) {
        cancelled.delete(form);
        form.reset();
        form.querySelector("[data-cell-error]")?.classList.add("hidden");
    } else if (form.dataset.cell === "text" && changed(form)) {
        saveCell(form);
    }
    if (refreshOnClose.has(popover)) {
        refreshOnClose.delete(popover);
        const row = form.closest("tr[id]")?.id;
        // After the picks still on their way.
        serial(target(form), async () => {
            const note = await showSaved(() => refreshView(row));
            if (note) report("saved", note);
        });
    }
}, true);

// ── Forms answered as JSON (`form[data-json]`: add a property, a new row, a filter, a row's
//    form). A refusal keeps the form open with what was typed and the reason in its
//    `[data-form-error]` (else in the status line). A saved one swaps the view in, reloads
//    (`data-json="reload"`) or goes to `data-done`. ──

document.addEventListener("submit", event => {
    const form = event.target.closest?.("form[data-json]");
    if (!form) return;
    event.preventDefault();
    const submitter = event.submitter;
    serial(target(form), async () => {
        const slot = form.querySelector("[data-form-error]");
        slot?.classList.add("hidden");
        begin();
        let ok = false;
        let note;
        try {
            const result = await post(form, submitter);
            if (result.error) {
                if (slot) {
                    report("refused", result.error, { inline: true });
                    slot.textContent = result.error;
                    slot.classList.remove("hidden");
                    describe(form, slot, true);
                } else {
                    report("refused", result.error);
                }
                return;
            }
            ok = true;
            if (result.row && "newRow" in form.dataset) note = await newRow(form, result.row);
            else if (result.done) location.assign(result.done);
            else if (form.dataset.done) location.assign(form.dataset.done);
            else if (form.dataset.json === "reload" || !document.querySelector("[data-view-body]")) location.reload();
            else note = await showSaved(refreshView);
        } catch {
            failed = () => form.requestSubmit(submitter);
            report("failed");
        } finally {
            end(ok, note);
        }
    }, false);
});

// A new row (`form[data-new-row]`, answered with `{"row": id}`): in a table it comes in at
// once, kept even if the filter hides it, with its title open for typing; elsewhere it opens
// at `data-new-row` + its id, where the title field has focus.
async function newRow(form, row) {
    if (document.querySelector("[data-view-body] table")) {
        const note = await showSaved(() => refreshView(null, row));
        if (note) return note;
        const title = document.querySelector(
            `tr[id$="-r-${CSS.escape(row)}"] td:first-child button[popovertarget]`);
        if (title) {
            title.click();
            return;
        }
    }
    if (form.dataset.newRow) location.assign(form.dataset.newRow + row);
    else return showSaved(refreshView);
}

// ── A form whose fields save one by one (`form[data-fields]`: a row opened as a page). Each
//    `[data-save]` holds one field and the URL it saves to (the cell route); its values go
//    under their own names, or under `data-save-as`. Text saves when it loses focus or on
//    Enter, picks at once; a refusal shows under the field, and read-only values
//    (`[data-computed][id]`) are swapped in after each save. Without the script the form's
//    own button posts every field at once. ──

const dirtyFields = new Set();
const fieldOf = element => {
    const field = element.closest?.("form[data-fields] [data-save]");
    return field?.dataset.save && !element.matches("input[data-filter]") ? field : null;
};

function fieldBody(field) {
    const body = new URLSearchParams();
    for (const input of field.querySelectorAll("input[name], select[name], textarea[name]")) {
        if (input.disabled) continue;
        if ((input.type === "checkbox" || input.type === "radio") && !input.checked) continue;
        body.append(field.dataset.saveAs || input.name, input.value);
    }
    if (field.dataset.base !== undefined) body.append("base", field.dataset.base);
    return body;
}

// What each field has on its way, without its tag: a second trigger of one save (Enter fires
// both `change` and `submit`) is dropped.
const pendingField = new WeakMap();
function saveField(field) {
    dirtyFields.delete(field);
    adoptTheirs(field);
    const values = fieldBody(field);
    values.delete("base");
    if (pendingField.get(field) === values.toString()) return;
    pendingField.set(field, values.toString());
    serial(field.dataset.save, async () => {
        try {
            await sendField(field);
        } finally {
            pendingField.delete(field);
        }
    });
}

async function sendField(field, keepalive = false) {
    begin();
    let ok = false;
    let note;
    try {
        const response = await fetch(field.dataset.save, {
            method: "POST",
            body: fieldBody(field),
            headers: { Accept: "application/json" },
            keepalive,
        });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const answer = response.headers.get("content-type")?.includes("json") ? await response.json() : {};
        keepBase(field, answer);
        if (answer.error) {
            report("refused", answer.error, { inline: true });
            editError(field, answer.error);
            return;
        }
        ok = true;
        editError(field, "");
        if (!keepalive) note = await showSaved(refreshComputed);
    } catch {
        failed = () => saveField(field);
        report("failed");
    } finally {
        end(ok, note);
    }
}

async function refreshComputed() {
    if (!document.querySelector("[data-computed][id]")) return;
    const fresh = await fetchPage(location.href);
    for (const element of document.querySelectorAll("[data-computed][id]")) {
        const next = fresh.getElementById(element.id);
        if (next) element.replaceWith(document.importNode(next, true));
    }
}

document.addEventListener("input", event => {
    const field = fieldOf(event.target);
    if (field) dirtyFields.add(field);
});
document.addEventListener("change", event => {
    const field = fieldOf(event.target);
    if (field) saveField(field);
});
document.addEventListener("submit", event => {
    const form = event.target.closest?.("form[data-fields]");
    if (!form) return;
    event.preventDefault();
    // Enter in a field saves that field.
    const field = fieldOf(document.activeElement ?? form);
    if (field && form.contains(field)) saveField(field);
});

// ── Leaving waits for saves: a link followed while a write runs, or while typed text is not
//    saved yet, goes once everything has landed (at most 5 seconds). ──

document.addEventListener("click", event => {
    const link = event.target.closest?.("a[href]");
    if (!link || event.defaultPrevented || event.button !== 0 || link.target
        || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    for (const field of [...dirtyFields]) saveField(field);
    for (const form of [...timers.keys()]) autosave(form);
    if (queues.size === 0 && busy === 0) return;
    event.preventDefault();
    const started = Date.now();
    const go = () => {
        if ((queues.size === 0 && busy === 0) || Date.now() - started > 5000) location.assign(link.href);
        else setTimeout(go, 50);
    };
    go();
});

// ── The property editor (`[data-property-edit]`): each control saves on its own, in place.
//    Selects and checkboxes save on change, text fields when they lose focus or on Enter.
//    A refusal shows under the field, which keeps what was typed. An option change swaps in
//    the editor as the server renders it (`data-src`); the view catches up when the menu
//    closes. ──

const editorsChanged = new Set();
const menusChanged = new WeakSet();

function editErrorAnchor(field, form) {
    if (!field || field.type === "submit") return form;
    return field.closest("label") ?? field;
}

function editError(anchor, message) {
    let slot = anchor.nextElementSibling?.matches?.("[data-edit-error]") ? anchor.nextElementSibling : null;
    if (!message) {
        describe(anchor, slot, false);
        slot?.remove();
        return;
    }
    if (!slot) {
        slot = document.createElement("p");
        slot.dataset.editError = "";
        slot.setAttribute("role", "alert");
        slot.className = "px-1 text-xs text-error";
        anchor.after(slot);
    }
    slot.textContent = message;
    if (anchor.tagName !== "FORM") describe(anchor, slot, true);
}

const lastSaved = field => field.dataset.saved ?? field.defaultValue;

// Whether a field still needs saving: changed since its last save, or showing a refusal.
function unsaved(field, form) {
    const anchor = editErrorAnchor(field, form);
    return field.value !== lastSaved(field) || !!anchor.nextElementSibling?.matches?.("[data-edit-error]");
}

function saveEdit(form, field, submitter) {
    const key = `${target(form)} ${field?.name ?? ""}`;
    // A field's latest value wins; each click on an option's button counts.
    serial(key, () => sendEdit(form, field, submitter), !submitter);
}

async function sendEdit(form, field, submitter) {
    const editor = form.closest("[data-property-edit]") ?? field?.closest("[data-property-edit]");
    let body;
    if (field?.matches("[data-rename]")) {
        body = new URLSearchParams({ action: "rename", name: field.value });
    } else {
        body = new URLSearchParams(new FormData(form, submitter));
        // The name field joins the settings form for a plain post; here it saves on its own.
        if ([...form.elements].some(element => element.matches("[data-rename]"))) body.delete("name");
    }
    const anchor = editErrorAnchor(field ?? submitter, form);
    const before = field?.dataset.saved;
    if (field && "value" in field) field.dataset.saved = field.value;
    const restore = () => {
        if (!field) return;
        if (before === undefined) delete field.dataset.saved;
        else field.dataset.saved = before;
    };
    begin();
    let ok = false;
    let note;
    try {
        const answer = await post(form, submitter, body);
        if (answer.error) {
            report("refused", answer.error, { inline: true });
            editError(anchor, answer.error);
            restore();
            return;
        }
        ok = true;
        editError(anchor, "");
        editorsChanged.add(editor?.dataset.propertyEdit);
        if (field?.matches("[data-rename]")) {
            const menu = editor?.closest("[popover]")?.id;
            const header = menu && document.getElementById(`${menu}-label`);
            if (header) header.textContent = field.value.trim();
        }
        if (form.dataset.edit === "swap" && editor) {
            note = await showSaved(() => swapEditor(editor, form, submitter));
        }
    } catch {
        restore();
        failed = () => saveEdit(form, field, submitter);
        report("failed");
    } finally {
        end(ok, note);
    }
}

// The editor as the server renders it now, with the same options open and focus back on
// the control that was used (or on "New option" after an add).
async function swapEditor(editor, form, submitter) {
    const open = [...editor.querySelectorAll("li[data-option] > details[open]")]
        .map(details => details.parentElement.dataset.option);
    const option = form.closest("li[data-option]")?.dataset.option;
    const focus = option && submitter?.name
        ? `li[data-option="${CSS.escape(option)}"] button[name="${submitter.name}"][value="${CSS.escape(submitter.value)}"]`
        : form.elements.op?.value === "add" ? "input[data-new-option]" : null;
    const fresh = (await fetchPage(editor.dataset.src))
        .querySelector(`[data-property-edit="${CSS.escape(editor.dataset.propertyEdit)}"]`);
    if (!fresh) return;
    editor.replaceChildren(...document.importNode(fresh, true).childNodes);
    for (const id of open) {
        editor.querySelector(`li[data-option="${CSS.escape(id)}"] > details`)?.setAttribute("open", "");
    }
    if (focus) editor.querySelector(focus)?.focus();
}

function editForm(field) {
    const form = field?.form;
    return form?.matches("[data-edit]") && form.closest("[data-property-edit]") ? form : null;
}

document.addEventListener("change", event => {
    const field = event.target;
    const form = editForm(field);
    if (!form) return;
    // A new option is added on Enter only, not when the field loses focus.
    if (form.elements.op?.value === "add") return;
    const text = !["checkbox", "radio", "select-one"].includes(field.type);
    if (text && !unsaved(field, form)) return;
    saveEdit(form, field, null);
});

document.addEventListener("submit", event => {
    const form = event.target.closest?.("form[data-edit]");
    if (!form?.closest("[data-property-edit]")) return;
    event.preventDefault();
    if (event.submitter) {
        saveEdit(form, null, event.submitter);
        return;
    }
    // Enter in a text field: save it unless its change is saved or on its way already.
    const field = document.activeElement;
    if (field?.form === form && (form.elements.op?.value === "add" || unsaved(field, form))) {
        saveEdit(form, field, null);
    }
});

document.addEventListener("toggle", event => {
    if (event.newState !== "closed" || !event.target.hasAttribute?.("popover")) return;
    const editor = event.target.querySelector?.("[data-property-edit]");
    const edited = editor && editorsChanged.delete(editor.dataset.propertyEdit);
    if (edited || menusChanged.has(event.target)) {
        menusChanged.delete(event.target);
        showSaved(refreshView).then(note => { if (note) report("saved", note); });
    }
}, true);

// ── Dialogs (`dialog.modal[data-close-href]`, shown without script by `modal-open`): opened
//    as real modals, so focus moves in and stays, and Escape closes; closing goes to
//    `data-close-href`. The control that opened one gets focus back afterwards. ──

const OPENER = "oxidt-notes-opener";
// The control to focus again: the one outside every popover that opened the menu holding
// `element`, by its `popovertarget`, else by its id.
function openerOf(element) {
    let at = element;
    for (let popover = at?.closest?.("[popover]"); popover?.id; popover = at?.closest?.("[popover]")) {
        const invoker = document.querySelector(`[popovertarget="${CSS.escape(popover.id)}"]`);
        if (!invoker) break;
        at = invoker;
    }
    const key = at?.getAttribute?.("popovertarget");
    if (key) return `[popovertarget="${CSS.escape(key)}"]`;
    return at?.id ? `#${CSS.escape(at.id)}` : null;
}
document.addEventListener("click", event => {
    const link = event.target.closest?.("a[href]");
    if (!link || !/[?&](edit|change)=/.test(link.search)) return;
    const opener = openerOf(link);
    if (opener && !document.querySelector("dialog.modal[data-close-href]")) {
        try { sessionStorage.setItem(OPENER, opener); } catch {}
    }
}, true);
{
    const dialogs = document.querySelectorAll("dialog.modal[data-close-href]");
    for (const dialog of dialogs) {
        dialog.classList.remove("modal-open");
        dialog.showModal();
        dialog.addEventListener("close", () => location.assign(dialog.dataset.closeHref));
    }
    if (!dialogs.length) {
        try {
            const opener = sessionStorage.getItem(OPENER);
            sessionStorage.removeItem(OPENER);
            if (opener) document.querySelector(opener)?.focus();
        } catch {}
    }
}

// ── Tab and Shift+Tab in a cell's text editor save it and move to the next or previous
//    cell of the table; Enter and Escape keep their meaning. ──

document.addEventListener("keydown", event => {
    if (event.key !== "Tab" || event.altKey || event.ctrlKey || event.metaKey) return;
    const form = event.target.closest?.("form[data-cell='text']");
    const popover = form?.closest("[popover]");
    const table = popover?.closest("table");
    if (!table) return;
    const cells = [...table.querySelectorAll("td button[popovertarget], td button[aria-pressed]")];
    const here = cells.findIndex(cell => cell.getAttribute("popovertarget") === popover.id);
    const next = cells[here + (event.shiftKey ? -1 : 1)];
    if (here < 0 || !next) return;
    event.preventDefault();
    popover.hidePopover();
    next.focus();
}, true);

// ── An editor or a menu opens with the caret after its text: focus alone puts it before. An
//    email field cannot place it, so all of it is selected. ──

document.addEventListener("focusin", event => {
    const field = event.target;
    if (!field.matches?.("[popover] input[autofocus]:is([type=text], [type=url], [type=tel], [type=email])")) return;
    if (field.selectionEnd === null) field.select();
    else field.setSelectionRange(field.value.length, field.value.length);
});

// ── The arrow keys move between the cells of a table (`[data-grid]`), its header and its
//    "New row" included. In an editor or a menu they keep their meaning. ──

const gridStop = cell => cell?.matches("[tabindex]") ? cell : cell?.querySelector(
    "button[popovertarget], button[aria-pressed], form[data-new-row] button, [tabindex='-1']");

document.addEventListener("keydown", event => {
    const step = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[event.key];
    if (!step || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const cell = event.target.closest?.("[data-grid] :is(td, th)");
    if (!cell || event.target.closest("[popover], [data-resize]")) return;
    const row = cell.parentElement;
    let next;
    if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        next = gridStop(row.cells[cell.cellIndex + step]);
    } else {
        const beside = cell.closest("table").rows[row.rowIndex + step];
        // "New row" is one cell as wide as the table.
        next = gridStop(beside?.cells.length === 1 ? beside.cells[0] : beside?.cells[cell.cellIndex]);
    }
    event.preventDefault();
    // Focus alone leaves a cell that is partly in sight cut off.
    next?.focus({ preventScroll: true });
    next?.scrollIntoView({ block: "nearest", inline: "nearest" });
});

// ── A table's header row stays at the top of the window while the page scrolls past it. ──

function pinHeads() {
    for (const grid of document.querySelectorAll("[data-grid]")) {
        grid.style.setProperty("--head", `${Math.max(0, -grid.getBoundingClientRect().top)}px`);
    }
}
addEventListener("scroll", pinHeads, { passive: true });
addEventListener("resize", pinHeads);
pinHeads();

// ── Formulas (`[data-formula]`, the URL that checks one): while one is typed, its result
//    type or its error shows in the form's `[data-formula-status]`. ──

let formulaTimer;
document.addEventListener("input", event => {
    const field = event.target.closest?.("[data-formula]");
    if (!field?.dataset.formula) return;
    clearTimeout(formulaTimer);
    formulaTimer = setTimeout(() => checkFormula(field), 300);
});
async function checkFormula(field) {
    const status = field.closest("label, form")?.querySelector("[data-formula-status]");
    if (!status) return;
    const body = new URLSearchParams({ expression: field.value });
    if (field.dataset.property) body.set("property", field.dataset.property);
    try {
        const response = await fetch(field.dataset.formula, {
            method: "POST",
            body,
            headers: { Accept: "application/json" },
        });
        const answer = response.ok ? await response.json() : {};
        status.textContent = answer.error ?? (answer.type ? say("Result: {type}").replace("{type}", answer.type) : "");
        status.classList.toggle("text-error", !!answer.error);
    } catch {}
}

// ── A rollup's fields (`[data-rollup]`): the relation narrows the properties to its target's,
//    the property narrows the calculations to the ones that fit it. Runs before a change
//    saves, so what goes out fits. ──

function narrowRollup(box) {
    const relation = box.querySelector("[name=rollup_relation]");
    const property = box.querySelector("[name=rollup_property]");
    const fn = box.querySelector("[name=rollup_function]");
    if (!relation || !property || !fn) return;
    const pick = (select, keep) => {
        for (const option of select.options) option.hidden = option.disabled = !keep(option);
        if (select.selectedOptions[0]?.hidden) {
            const first = [...select.options].find(option => !option.hidden);
            if (first) first.selected = true;
        }
    };
    pick(property, option => option.dataset.relation === relation.value);
    const fits = (property.selectedOptions[0]?.dataset.functions ?? "").split(" ");
    pick(fn, option => fits.includes(option.value));
}
document.addEventListener("change", event => {
    const box = event.target.closest?.("[data-rollup]");
    if (box) narrowRollup(box);
}, true);
document.querySelectorAll("[data-rollup]").forEach(narrowRollup);
new MutationObserver(() => document.querySelectorAll("[data-rollup]").forEach(narrowRollup))
    .observe(document.body, { childList: true, subtree: true });

// ── Find as you type (`input[data-filter]`): properties, their types and the rows a relation
//    can link to. It hides the `[data-option]` labels of its own picker (`[data-picker]`,
//    else its form) that do not match; Enter picks the first one left. ──

function options(filter) {
    return (filter.closest("[data-picker]") ?? filter.form)?.querySelectorAll("[data-option]") ?? [];
}
document.addEventListener("input", event => {
    const filter = event.target.closest?.("input[data-filter]");
    if (!filter) return;
    const picker = filter.closest("[data-picker][data-search]");
    if (picker) return searchPicker(picker, filter.value.trim());
    const query = filter.value.trim().toLowerCase();
    const choices = options(filter);
    let matches = 0;
    for (const option of choices) {
        const name = option.dataset.option || option.textContent;
        option.hidden = !name.toLowerCase().includes(query);
        if (!option.hidden) matches++;
    }
    const empty = filter.closest("[data-picker]")?.querySelector("[data-picker-empty]");
    if (empty) empty.hidden = matches > 0;
});

// A picker with `data-search` (a relation's rows, a reference's targets) asks the app as you
// type: `GET {data-search}?q=` answers `{"items": [{"id", "title"}]}`, a first page. The
// ticked choices stay first; the rest are replaced by the answer.
const searches = new WeakMap();
function searchPicker(picker, query) {
    clearTimeout(searches.get(picker)?.timer);
    const timer = setTimeout(async () => {
        const asked = (searches.get(picker)?.asked ?? 0) + 1;
        searches.set(picker, { asked });
        let items;
        try {
            const url = `${picker.dataset.search}?q=${encodeURIComponent(query)}`;
            const response = await fetch(url, { headers: { Accept: "application/json" } });
            if (!response.ok) throw new Error(`HTTP ${response.status}`);
            items = (await response.json()).items ?? [];
        } catch {
            return report("refused", say("Search failed. Try again."));
        }
        if (searches.get(picker)?.asked !== asked) return;
        const list = picker.querySelector("[data-option]")?.parentElement
            ?? picker.querySelector("[data-picker-empty]")?.parentElement;
        if (!list) return;
        const kept = new Set();
        for (const option of list.querySelectorAll("[data-option]")) {
            const input = option.querySelector("input");
            if (input?.checked) kept.add(input.value);
            else option.remove();
        }
        const one = picker.hasAttribute("data-one");
        for (const item of items) {
            if (kept.has(item.id)) continue;
            const label = document.createElement("label");
            label.dataset.option = "";
            label.className = "flex cursor-pointer items-center gap-2 rounded-field px-2 py-1 text-sm hover:bg-base-200 has-[:focus-visible]:bg-base-200";
            const input = document.createElement("input");
            input.type = one ? "radio" : "checkbox";
            input.name = picker.dataset.name;
            input.value = item.id;
            input.className = one ? "radio radio-xs" : "checkbox checkbox-xs";
            const title = document.createElement("span");
            title.className = item.title ? "truncate" : "text-base-content/50";
            title.textContent = item.title || say("Untitled");
            label.append(input, title);
            list.append(label);
        }
        const empty = list.querySelector("[data-picker-empty]");
        if (empty) empty.hidden = list.querySelector("[data-option]") !== null;
    }, 200);
    searches.set(picker, { ...searches.get(picker), timer });
}
document.addEventListener("keydown", event => {
    const filter = event.target.closest?.("input[data-filter]");
    if (!filter || event.key !== "Enter") return;
    event.preventDefault();
    const choice = [...options(filter)].find(option => !option.hidden);
    if (choice?.matches("details")) {
        choice.open = true;
        choice.querySelector("summary").focus();
    } else {
        choice?.querySelector("input")?.click();
    }
}, true);

// ── Pickers in menus (`form[data-pick]`: Properties, Group by): a tick submits the form; a
//    checkbox list opens again after the page reloads, at the same pane, so several can be
//    ticked in a row. ──

const REOPEN = "oxidt-notes-reopen";
document.addEventListener("change", event => {
    // A checkbox may join its form from elsewhere in the list, through its `form` attribute.
    const own = event.target.form;
    const form = event.target.closest?.("form[data-pick]") ?? (own?.matches("[data-pick]") ? own : null);
    if (!form) return;
    const popover = form.closest("[popover]");
    const pane = form.closest("details[data-pane]")?.dataset.pane ?? "";
    if (event.target.type === "checkbox" && popover?.id) {
        try { sessionStorage.setItem(REOPEN, JSON.stringify([popover.id, pane])); } catch {}
    }
    form.requestSubmit();
});
try {
    const [id, pane] = JSON.parse(sessionStorage.getItem(REOPEN) ?? "[]");
    sessionStorage.removeItem(REOPEN);
    const popover = document.getElementById(id ?? "");
    if (pane) popover?.querySelector(`details[data-pane="${CSS.escape(pane)}"]`)?.setAttribute("open", "");
    popover?.showPopover();
} catch {}

// ── Board: drag a card to another column. The drop submits the card's own "Move to" form
//    for that column (`form[data-move-to]` in a `[data-card]`, columns `[data-column]`). ──

let dragged = null;
document.addEventListener("dragstart", event => {
    const card = event.target.closest?.("[data-card]");
    if (!card) return;
    dragged = card;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", card.dataset.card);
});
document.addEventListener("dragend", () => {
    dragged = null;
    document.querySelectorAll("[data-column][data-over]").forEach(column => delete column.dataset.over);
});
document.addEventListener("dragover", event => {
    const column = event.target.closest?.("[data-column]");
    if (!dragged || !column) return;
    event.preventDefault();
    document.querySelectorAll("[data-column][data-over]").forEach(other => {
        if (other !== column) delete other.dataset.over;
    });
    column.dataset.over = "";
});
document.addEventListener("drop", event => {
    const column = event.target.closest?.("[data-column]");
    if (!dragged || !column) return;
    event.preventDefault();
    delete column.dataset.over;
    const form = dragged.querySelector(`form[data-move-to="${CSS.escape(column.dataset.column)}"]`);
    dragged = null;
    if (form) saveCell(form);
});

// ── Column widths (`[data-resize]`, the right edge of a table header: its value is the URL
//    that saves, `data-property` the column). Dragged, the column follows the pointer;
//    released, its width is saved to the view and nothing reloads; Escape puts it back. With
//    focus, Left and Right change it by 16 px. A width stays within the edge's
//    `aria-valuemin` and `aria-valuemax`, and is never less than the column's content. The
//    view is not swapped under a width that is being dragged or is on its way (`held`): the
//    page catches up once it is stored. ──

let drag = null;
const resizing = new Set();
let widths = 0;
let refreshLater = false;

// Whether a swap of the view must wait: a width is not stored yet, or changed while the page
// was fetched (`seen`: `widths` before the fetch).
function held(seen) {
    if (!resizing.size && seen === widths) return false;
    refreshLater = true;
    settle();
    return true;
}
function settle() {
    if (resizing.size || !refreshLater) return;
    refreshLater = false;
    document.dispatchEvent(new Event("oxidt-notes-changed"));
}

const widthOf = handle => Number(handle.getAttribute("aria-valuenow"));
function setWidth(handle, width) {
    const th = handle.parentElement;
    width = Math.round(Math.min(
        Math.max(width, Number(handle.getAttribute("aria-valuemin"))),
        Number(handle.getAttribute("aria-valuemax"))));
    widths++;
    th.style.width = th.style.minWidth = `${width}px`;
    // A column is never narrower than its content: the width kept is the width shown.
    const shown = Math.ceil(th.getBoundingClientRect().width - 0.01);
    if (shown > width) {
        width = shown;
        th.style.width = th.style.minWidth = `${width}px`;
    }
    handle.setAttribute("aria-valuenow", width);
    // The pinned column's width is the table's scroll padding too.
    if (!th.previousElementSibling) th.closest(".overflow-x-auto")?.style.setProperty("--pinned", `${width}px`);
}

function saveWidth(handle) {
    resizing.add(handle);
    serial(`${handle.dataset.resize} ${handle.dataset.property}`, async () => {
        const width = widthOf(handle);
        begin();
        let ok = false;
        try {
            const response = await fetch(handle.dataset.resize, {
                method: "POST",
                body: new URLSearchParams({ property: handle.dataset.property, width }),
                headers: { Accept: "application/json" },
            });
            if (!response.ok) throw new Error(`HTTP ${response.status}`);
            const answer = response.headers.get("content-type")?.includes("json") ? await response.json() : {};
            if (answer.error) {
                report("refused", answer.error);
                // The column goes back to the width that is stored.
                refreshLater = true;
            } else {
                ok = true;
            }
        } catch {
            failed = () => saveWidth(handle);
            report("failed");
        } finally {
            end(ok);
            // Unless a newer width of this column is still waiting.
            if (widthOf(handle) === width) resizing.delete(handle);
            settle();
        }
    });
}

function endDrag(save) {
    const { handle, pointer, width } = drag;
    drag = null;
    delete handle.dataset.resizing;
    if (handle.hasPointerCapture(pointer)) handle.releasePointerCapture(pointer);
    if (save && widthOf(handle) !== width) return saveWidth(handle);
    setWidth(handle, width);
    resizing.delete(handle);
    settle();
}
document.addEventListener("pointerdown", event => {
    const handle = event.target.closest?.("[data-resize]");
    if (!handle || event.button !== 0 || drag) return;
    handle.setPointerCapture(event.pointerId);
    handle.dataset.resizing = "";
    resizing.add(handle);
    drag = { handle, pointer: event.pointerId, x: event.clientX, width: widthOf(handle) };
});
document.addEventListener("pointermove", event => {
    if (event.pointerId === drag?.pointer) setWidth(drag.handle, drag.width + event.clientX - drag.x);
});
document.addEventListener("pointerup", event => {
    if (event.pointerId === drag?.pointer) endDrag(true);
});
document.addEventListener("pointercancel", event => {
    if (event.pointerId === drag?.pointer) endDrag(false);
});
document.addEventListener("keydown", event => {
    if (drag) {
        if (event.key !== "Escape") return;
        event.preventDefault();
        return endDrag(false);
    }
    const handle = event.target.closest?.("[data-resize]");
    const step = { ArrowLeft: -16, ArrowRight: 16 }[event.key];
    if (!handle || !step || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const before = widthOf(handle);
    setWidth(handle, before + step);
    if (widthOf(handle) !== before) saveWidth(handle);
}, true);

// A sheet can be dragged down by its grip. Scrolling the fields never dismisses it.
document.addEventListener("pointerdown", event => {
    const grip = event.target.closest?.("[data-sheet-grip]");
    if (!grip || !event.isPrimary || event.button !== 0) return;
    const menu = grip.closest("[data-db-menu]");
    event.preventDefault(); // Keep focus inside so closing restores it to the invoker.
    grip.setPointerCapture(event.pointerId);
    grip.onpointermove = move => {
        menu.style.translate = `0 ${Math.max(0, move.clientY - event.clientY)}px`;
    };
    grip.onpointerup = up => {
        if (up.clientY - event.clientY > 80) menu.hidePopover();
    };
    grip.onlostpointercapture = () => {
        menu.style.translate = "";
        grip.onpointermove = grip.onpointerup = grip.onlostpointercapture = null;
    };
});

const sheets = matchMedia("(width < 40rem)");
sheets.addEventListener("change", () => {
    document.querySelectorAll("[data-db-menu]:popover-open").forEach(fitPopover);
});

// ── Every menu and cell editor stays inside the window: one that would leave it slides
//    back in by the overflow. ──

document.addEventListener("toggle", event => {
    const popover = event.target;
    if (!(popover instanceof HTMLElement) || !popover.hasAttribute("popover")) return;
    if (event.newState === "open") fitPopover(popover);
}, true);
function fitPopover(popover) {
    popover.style.translate = "";
    if (popover.matches("[data-db-menu]") && sheets.matches) {
        if (!popover.contains(document.activeElement)) {
            popover.querySelector("header button").focus({ preventScroll: true });
        }
        return;
    }
    const margin = 8;
    const width = document.documentElement.clientWidth;
    const box = popover.getBoundingClientRect();
    let shift = 0;
    if (box.right > width - margin) shift = width - margin - box.right;
    if (box.left + shift < margin) shift = margin - box.left;
    if (shift) popover.style.translate = `${Math.round(shift)}px 0`;
}

// ── `[[links]]` in a Markdown editor inside `[data-page-links]` (the app's link routes;
//    `data-from` is the page or row the text belongs to), through the editor's host hooks:
//    its textarea carries `data-wiki-links` and `data-completion-triggers='["[["]'`.
//    `[[` completes from `GET {routes}?q=` and writes `[[id]]`; each `[[target]]` shows as
//    its target's current title (`GET {routes}/resolve?targets=["…"]&from=`), plain text
//    when it resolves to nothing; a link opens on Cmd/Ctrl+click while editing and on a
//    click when read-only. Coming back to the tab resolves the links again (a rename, a
//    trash or a restore elsewhere). ──

function linkRoutes(event) {
    const links = event.target.closest?.("[data-page-links]");
    return links ? { base: links.dataset.pageLinks, from: links.dataset.from } : null;
}
async function getJson(url) {
    const response = await fetch(url, { headers: { Accept: "application/json" } });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    return response.json();
}
document.addEventListener("markdown-complete", event => {
    const routes = linkRoutes(event);
    if (!routes || event.detail.trigger !== "[[") return;
    event.preventDefault();
    getJson(`${routes.base}?q=${encodeURIComponent(event.detail.query)}`)
        .then(answer => event.detail.respond((answer.items ?? []).map(item => ({
            label: item.title || say("Untitled"),
            detail: item.place || undefined,
            insert: `[[${item.id}]]`,
        }))))
        .catch(() => event.detail.respond([]));
});
document.addEventListener("markdown-resolve", event => {
    const routes = linkRoutes(event);
    if (!routes) return;
    event.preventDefault();
    const from = routes.from ? `&from=${encodeURIComponent(routes.from)}` : "";
    getJson(`${routes.base}/resolve?targets=${encodeURIComponent(JSON.stringify(event.detail.targets))}${from}`)
        .then(event.detail.respond)
        .catch(() => event.detail.respond(null));
});
document.addEventListener("markdown-link", event => {
    if (!linkRoutes(event)) return;
    const href = event.detail.href;
    if (/^\/(?!\/)/.test(href ?? "")) {
        event.preventDefault();
        location.assign(href);
    } else if (/^https?:\/\//.test(href ?? "")) {
        event.preventDefault();
        open(href, "_blank", "noopener");
    }
});
addEventListener("focus", () => {
    for (const host of document.querySelectorAll("[data-page-links] oxidt-markdown-editor")) host.editor?.refreshLinks?.();
});

// Started: the Save buttons hide and the find-as-you-type boxes show.
document.documentElement.dataset.js = "";
})();
"###;
