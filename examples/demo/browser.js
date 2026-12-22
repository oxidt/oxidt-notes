// Run with `just browser`. The Rust test owns the server and seeds its database.
import { $ } from "bun";
import assert from "node:assert/strict";

const browser = (...args) => $`agent-browser --session notes-${process.pid} ${args}`.quiet();
const click = selector => browser("click", selector);
const wait = async condition => {
    const { exitCode } = await browser("wait", "--fn", condition).nothrow();
    assert.equal(exitCode, 0, `never came true: ${condition}`);
};
const read = async expression => (await browser("--json", "eval", expression).json()).data.result;
const search = "#db-filter input[data-filter]";
const rowSearch = "[data-row-search] input[type=search]";
const results = "document.querySelector('[data-search-results]')?.innerText";
const rule = "#db-filter details[open]";
const rows = "Array.from(document.querySelectorAll('tbody tr[id]'), row => row.innerText)";

try {
    await browser("set", "viewport", 320, 680);
    await browser("open", Bun.argv[2]);
    await browser("wait", "html[data-js]");
    await click("button[popovertarget=db-view-menu]:not([popovertargetaction])");
    await wait("!document.querySelector('#db-view-menu').getAnimations().length");
    await click("[data-pane=properties] > summary");
    const options = 'button[aria-label="Hours options"]';
    const box = await read(`document.querySelector('${options}').getBoundingClientRect().toJSON()`);
    assert.ok(box.width >= 40 && box.right <= 320, "long names must leave room for Edit");
    await click(options);
    await click(':popover-open a[href*="edit="]');
    await browser("wait", "dialog[open] #edit-title");
    await browser("press", "Escape");
    await wait("!location.search.includes('edit=') && document.readyState === 'complete'");

    // A backdrop tap should dismiss Sort without opening the Filter button behind it.
    await click("button[popovertarget=db-sort]:not([popovertargetaction])");
    const target = await read("document.querySelector('[popovertarget=db-filter]').getBoundingClientRect().toJSON()");
    assert.ok(await read("!!document.querySelector('#db-sort:popover-open')"));
    await browser("mouse", "move", target.x + 10, target.y + 10);
    await browser("mouse", "down", "left");
    await browser("mouse", "up", "left");
    await wait("!document.querySelector(':popover-open')");

    await click("button[popovertarget=db-filter]:not([popovertargetaction])");
    await wait("document.querySelector('#db-filter:popover-open')?.getAnimations().length === 0");
    const width = "document.querySelector('#db-filter').offsetWidth";
    assert.equal(await read(width), 320);
    const top = `document.querySelector('${search}').getBoundingClientRect().top`;
    const before = await read(top);
    await browser("fill", search, "missing");
    await browser("wait", "#db-filter [data-picker-empty]:not([hidden])");
    await browser("fill", search, "hou");
    assert.equal(await read(top), before);
    await browser("press", "Enter");
    await browser("select", `${rule} [name=operator]`, "is more than");
    await browser("fill", `${rule} [name=value]`, "3");
    await click(`${rule} button[type=submit]`);
    await wait(`${rows}.length === 2`);
    assert.ok((await read(rows)).every(row => !row.includes("Invite testers")));

    // Search works inside the saved filter. Keep focus and the caret across refreshes.
    await browser("fill", rowSearch, "PUB");
    await browser("press", "ArrowLeft");
    await wait(`${results}?.includes("1 of 2")`);
    assert.match((await read(rows))[0], /Publish docs/);
    assert.ok(await read(`document.activeElement.matches('${rowSearch}') && document.activeElement.selectionStart === 2`));
    assert.equal(await read("document.documentElement.scrollWidth"), 320);
    await browser("fill", rowSearch, "Invite");
    await wait(`${results}?.includes("No matching rows")`);
    assert.deepEqual(await read(rows), []);
    await click("[data-clear-search]");
    await wait(`${rows}.length === 2`);
    assert.ok(await read("!new URL(location.href).searchParams.has('search')"));

    // An accent or an IME: Chrome's last `input` still says `isComposing`. An agent's change
    // must not swap the field meanwhile; once it does, focus and the caret stay.
    const field = `document.querySelector('${rowSearch}')`;
    await browser("eval", `{
        const field = ${field};
        field.focus();
        field.dataset.before = "";
        field.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
        field.value = "pub";
        field.dispatchEvent(new InputEvent("input", { bubbles: true, isComposing: true }));
        document.dispatchEvent(new Event("oxidt-notes-changed"));
    }`);
    await Bun.sleep(1000);
    assert.ok(await read(`'before' in ${field}.dataset`), "a composition must not be swapped away");
    await browser("eval", `${field}.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }))`);
    await wait(`${results}?.includes("1 of 2")`);
    await browser("eval", `{
        const field = ${field};
        field.dataset.before = "";
        field.setSelectionRange(1, 1);
        document.dispatchEvent(new Event("oxidt-notes-changed"));
    }`);
    await wait(`!('before' in ${field}.dataset)`);
    assert.ok(await read(`document.activeElement === ${field} && ${field}.selectionStart === 1`));

    // A failed search says so and keeps the page; the next one clears it.
    await browser("eval", `window.samePage = true; window.realFetch = fetch;
        window.fetch = async () => new Response("", { status: 503 })`);
    await browser("fill", rowSearch, "Invite");
    await browser("wait", "[data-search-error]");
    await browser("eval", `document.dispatchEvent(new Event("oxidt-notes-changed"))`);
    await Bun.sleep(500);
    assert.ok(await read("window.samePage === true"), "a failed refresh must not reload the page");
    await browser("eval", "window.fetch = window.realFetch");
    await browser("fill", rowSearch, "");
    await wait(`${rows}.length === 2 && !document.querySelector('[data-search-error]')`);

    // The search survives sorting and reloading. Escape restores the filtered view.
    await browser("set", "viewport", 1280, 800);
    await browser("fill", rowSearch, "Delivery");
    await wait(`${results}?.includes("2 of 2")`);
    await click("button[popovertarget=db-sort]:not([popovertargetaction])");
    assert.ok(await read("document.querySelector('#db-sort:popover-open').offsetWidth < 400"));
    await browser("select", "#db-sort [name=property]", "Hours");
    await click("#db-sort button[type=submit]");
    await wait(`${rows}[0].includes("Publish docs")`);
    assert.match((await read(rows))[1], /Review copy/);
    await browser("reload");
    await wait(`${results}?.includes("2 of 2")`);
    await click(rowSearch);
    await browser("press", "Escape");
    await wait(`!${results}`);

    await click("button[popovertarget=db-more]:not([popovertargetaction])");
    await click('#db-more a[href*="chart="]');
    await browser("wait", "figure[data-genui=bar]");
    const bars = "Array.from(document.querySelectorAll('figure[data-genui=bar] li'), li => li.title)";
    assert.deepEqual(await read(bars), ["Publish docs: 4", "Review copy: 6"]);
    assert.equal(await read("!!document.querySelector('[data-view-body]')"), false);
    await browser("set", "viewport", 360, 800);
    await wait("!document.querySelector('.drawer-side').getAnimations({subtree:true}).length");
    await browser("find", "role", "link", "click", "--name", "Progress");
    await browser("wait", "figure[data-genui=bar]");
    assert.deepEqual(await read(bars), ["Publish docs: 75"]);
    assert.match(await read("document.querySelector('figure').innerText"), /Progress \(%\).*1 of 2/s);
    assert.equal(await read("document.documentElement.scrollWidth"), 360);
    const progress = await read("location.href");
    await browser("find", "role", "link", "click", "--name", "Back");
    await wait(`${rows}.length === 2`);

    // Submit the plain GET form directly, bypassing the live search handler.
    await browser("eval", `const field = document.querySelector('${rowSearch}');
        field.value = "75%"; field.form.submit()`);
    await wait(`${results}?.includes("1 of 2")`);
    assert.match((await read(rows))[0], /Publish docs/);
    await click("[data-clear-search]");
    await wait(`${rows}.length === 2`);

    // A bookmarked chart must stop showing a column once the view hides it.
    await click("button[popovertarget=db-view-menu]:not([popovertargetaction])");
    await wait("!document.querySelector('#db-view-menu').getAnimations().length");
    await click("[data-pane=properties] > summary");
    await click('li[data-option="Progress"] input[type=checkbox]');
    await wait("document.querySelector('thead') && !document.querySelector('thead').innerText.includes('Progress')");
    await browser("fill", rowSearch, "75%");
    await wait(`${results}?.includes("No matching rows")`);
    await browser("open", progress);
    await browser("wait", "[data-view-body]");
    assert.equal(await read("document.querySelectorAll('figure[data-genui]').length"), 0);

    // Saving a preview keeps the source view's ordering, filters and hidden columns.
    await browser("set", "viewport", 1280, 800);
    await click("button[popovertarget=db-more]:not([popovertargetaction])");
    await click('#db-more a[href*="chart="]');
    await browser("find", "role", "button", "click", "--name", "Save as chart");
    const form = "[data-chart-settings]";
    await browser("wait", form);
    assert.deepEqual(await read(bars), ["Publish docs: 4", "Review copy: 6"]);
    assert.doesNotMatch(await read(`document.querySelector('${form}').innerText`), /Progress/);
    await click(`${form} label:has([value=line])`);
    await click(`${form} button[type=submit]`);
    await browser("wait", "figure[data-genui=line] polyline");
    await browser("reload");
    await browser("wait", "figure[data-genui=line] polyline");
    assert.equal(await read("document.querySelectorAll('figure circle').length"), 2);

    // A new chart has independent settings and starts with all rows.
    await click("button[popovertarget=db-add-view]:not([popovertargetaction])");
    await click('#db-add-view button[value=chart]');
    await browser("wait", "figure[data-genui=bar]");
    await browser("select", `${form} [name=group_by]`, "Team");
    await click(`${form} button[type=submit]`);
    await wait("document.querySelector('figure')?.innerText.includes('Sum by Team')");
    assert.deepEqual(await read(bars), ["Delivery: 10", "Growth: 2"]);
    await browser("select", `${form} [name=aggregate]`, "Average");
    await click(`${form} button[type=submit]`);
    await wait("document.querySelector('figure')?.innerText.includes('Average by Team')");
    assert.deepEqual(await read(bars), ["Delivery: 5", "Growth: 2"]);
    await browser("set", "viewport", 360, 800);
    await browser("select", `${form} [name=metric]`, "Row count");
    await click(`${form} button[type=submit]`);
    await wait("document.querySelector('figure')?.innerText.includes('Row count by Team')");
    assert.deepEqual(await read(bars), ["Delivery: 2", "Growth: 1"]);
    assert.equal(await read("document.documentElement.scrollWidth"), 360);
    await browser("fill", rowSearch, "Publish docs");
    await wait(`${results}?.includes("1 of 3")`);
    assert.deepEqual(await read(bars), ["Delivery: 1"]);

    // A write that went through is saved, even when showing it fails: a retry would send it
    // twice. Here a cell and a new row.
    await browser("set", "viewport", 1280, 800);
    const url = new URL(Bun.argv[2]);
    const breakReads = `window.states = []; window.posts = 0;
        document.addEventListener("oxidt-notes-status", event => states.push(event.detail));
        const real = fetch;
        window.fetch = (url, init) => init?.method === "POST"
            ? (posts++, real(url, init)) : Promise.resolve(new Response("", { status: 503 }))`;
    const savedOnce = async () => {
        await wait("states.some(({ state }) => state === 'saved' || state === 'failed')");
        assert.deepEqual(await read("states.map(({ state }) => state)"), ["saving", "saved"]);
        assert.match(await read("states.at(-1).message"), /reload the page/);
        assert.equal(await read("posts"), 1);
    };
    await browser("open", url.href);
    await browser("wait", "html[data-js]");
    await browser("eval", breakReads);
    await click("tbody tr[id] td:first-child button[popovertarget]");
    await browser("fill", ":popover-open form[data-cell=text] input:not([type=hidden])", "Publish the docs");
    await browser("press", "Enter");
    await savedOnce();
    await browser("open", url.href);
    await browser("wait", "html[data-js]");
    assert.match((await read(rows))[0], /Publish the docs/);
    await browser("eval", breakReads);
    await click("[data-view-bar] form[data-new-row] button[type=submit]");
    await savedOnce();

    // Long titles, links and words stay inside a phone: in every view, and on the row's page.
    const long = Bun.argv[3];
    await browser("set", "viewport", 390, 800);
    await browser("open", long);
    await browser("wait", "html[data-js]");
    const pages = await read(`[...new Set([...document.querySelectorAll("[data-view-bar] a[href*='view=']")].map(a => a.href))]
        .filter(href => /[?]view=[^&]*$/.test(href)).concat(document.querySelector("tbody tr[id] a[href*='row=']").href)`);
    assert.equal(pages.length, 4, "a table, a list, a board and a row");
    for (const page of pages) {
        await browser("open", page);
        await browser("wait", "html[data-js]");
        assert.equal(await read("document.documentElement.scrollWidth"), 390, page);
    }
    // The long values are there, inside the link that opens the row, and none is cut off at
    // the edge of its card or its line.
    for (const page of pages.slice(1, 3)) {
        await browser("open", page);
        const cut = await read(`[...document.querySelectorAll("[data-view-body] li, [data-card]")]
            .filter(item => item.scrollWidth > item.clientWidth).length`);
        assert.equal(cut, 0, page);
        const inside = `[...document.querySelectorAll("[data-view-body] a[href*='row=']")]
            .find(link => link.innerText.startsWith("Row 1 ")).innerText`;
        assert.equal((await read(inside)).match(/(unbroken)+/g).length, 2, "the link and the note");
    }

    // The header stays in sight while the page scrolls, and its menu opens at it.
    await browser("set", "viewport", 900, 600);
    await browser("open", long);
    await browser("wait", "html[data-js]");
    // Clicks must not land while the page still glides to a focused cell.
    await browser("eval", "document.documentElement.style.setProperty('scroll-behavior', 'auto', 'important')");
    const widest = "Math.max(...[...document.querySelectorAll('thead th')].slice(0, 5).map(th => th.offsetWidth))";
    assert.ok(await read(widest) <= 300, "a long word must not widen its column");
    const tops = "[...document.querySelectorAll('thead th')].map(th => Math.round(th.getBoundingClientRect().top))";
    assert.ok((await read(tops)).every(top => top > 0));
    await browser("eval", "scrollTo(0, 700)");
    await wait(`${tops}.every(top => top === 0)`);
    const inHeader = "document.elementFromPoint(document.querySelector('thead th').getBoundingClientRect().x + 20, 18).closest('thead')";
    assert.ok(await read(`!!${inHeader}`), "rows must pass under the header");
    await click("thead th:nth-child(2) button[popovertarget]");
    await wait("document.querySelector('thead :popover-open')?.getAnimations().length === 0");
    const menuTop = await read("document.querySelector('thead :popover-open').getBoundingClientRect().top");
    assert.ok(menuTop >= 0 && menuTop < 100, `the menu opens at ${menuTop}`);
    await browser("press", "Escape");
    await browser("eval", 'document.dispatchEvent(new Event("oxidt-notes-changed")); document.querySelector("thead").dataset.before = ""');
    await wait("!('before' in document.querySelector('thead').dataset)");
    await wait(`${tops}.every(top => top === 0)`);
    await browser("eval", "scrollTo(0, 0)");
    await wait(`${tops}.every(top => top > 0)`);

    // Arrow keys move between cells, computed ones too, and up into the header.
    const at = `(() => {
        const cell = document.activeElement.closest("td, th");
        return cell && !document.querySelector(":popover-open") ? [cell.parentElement.rowIndex, cell.cellIndex] : null;
    })()`;
    const press = async (...keys) => { for (const key of keys) await browser("press", key); };
    await browser("focus", "tbody tr[id] td:first-child button[popovertarget]");
    assert.deepEqual(await read(at), [1, 0]);
    await press("ArrowDown", "ArrowRight", "ArrowRight", "ArrowRight");
    assert.deepEqual(await read(at), [2, 3]);
    assert.equal(await read("document.activeElement.innerText"), "2");
    assert.ok(await read("document.activeElement.getBoundingClientRect().right <= document.querySelector('[data-grid]').getBoundingClientRect().right + 1"));
    await press("ArrowRight");
    assert.deepEqual(await read(at), [2, 4]);
    // Ticking swaps the view in; the keyboard stays on the box.
    await press("Space");
    await wait("document.querySelectorAll('tbody button[aria-pressed=true]').length === 1");
    assert.deepEqual(await read(at), [2, 4]);
    await press("ArrowUp", "ArrowUp");
    assert.deepEqual(await read(at), [0, 4]);
    await press("ArrowLeft", "ArrowLeft", "ArrowLeft", "ArrowLeft", "ArrowLeft", "ArrowDown");
    assert.deepEqual(await read(at), [1, 0], "the edge of the table stops it");
    // A cell reached upwards is not left under the header.
    await press(...Array(20).fill("ArrowDown"), ...Array(14).fill("ArrowUp"));
    assert.deepEqual(await read(at), [7, 0]);
    assert.ok(await read(`document.activeElement.getBoundingClientRect().top
        >= document.querySelector("thead").rows[0].cells[0].getBoundingClientRect().bottom`));
    // The last row is followed by "New row".
    await browser("focus", "tbody tr[id]:nth-last-child(2) td:nth-child(2) button");
    await press("ArrowDown");
    assert.ok(await read("document.activeElement.matches('tbody form[data-new-row] button')"));

    // Editing starts at the end of the text, by keyboard and by mouse; arrows stay in it.
    const second = "tbody tr[id]:nth-child(2) td:first-child button[popovertarget]";
    const caret = "[document.activeElement.selectionStart, document.activeElement.value]";
    await browser("focus", second);
    await press("Enter");
    await wait("document.activeElement.matches(':popover-open input')");
    assert.deepEqual(await read(caret), [5, "Row 2"]);
    await press("ArrowLeft");
    assert.deepEqual(await read(caret), [4, "Row 2"]);
    await press("Escape");
    await click(second);
    await wait("document.activeElement.matches(':popover-open input')");
    assert.deepEqual(await read(caret), [5, "Row 2"]);
    // The Escape just before must not throw this edit away, however soon it comes.
    await browser("keyboard", "type", "!");
    await press("Enter");
    await wait(`${rows}[1].includes("Row 2!")`);
    assert.deepEqual(await read(at), [2, 0]);
} finally {
    await browser("close");
}
