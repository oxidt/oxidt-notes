// Run with `just browser`. The Rust test owns the server and seeds its database.
import { $ } from "bun";
import assert from "node:assert/strict";

const browser = (...args) => $`agent-browser --session notes-${process.pid} ${args}`.quiet();
const click = selector => browser("click", selector);
const wait = condition => browser("wait", "--fn", condition);
const read = async expression => (await browser("--json", "eval", expression).json()).data.result;
const search = "#db-filter input[data-filter]";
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

    // Both the toolbar and the table have been replaced by the filter POST.
    await browser("set", "viewport", 1280, 800);
    await click("button[popovertarget=db-sort]:not([popovertargetaction])");
    assert.ok(await read("document.querySelector('#db-sort:popover-open').offsetWidth < 400"));
    await browser("select", "#db-sort [name=property]", "Hours");
    await click("#db-sort button[type=submit]");
    await wait(`${rows}[0].includes("Publish docs")`);
    assert.match((await read(rows))[1], /Review copy/);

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

    // A bookmarked chart must stop showing a column once the view hides it.
    await click("button[popovertarget=db-view-menu]:not([popovertargetaction])");
    await wait("!document.querySelector('#db-view-menu').getAnimations().length");
    await click("[data-pane=properties] > summary");
    await click('li[data-option="Progress"] input[type=checkbox]');
    await wait("document.querySelector('thead') && !document.querySelector('thead').innerText.includes('Progress')");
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
} finally {
    await browser("close");
}
