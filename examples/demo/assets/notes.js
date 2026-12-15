// oxidt-notes demo: what only this app needs. In-place editing for the database components
// comes from the registry's `db_script` component, which every page renders.

// ── The Markdown editor, made chromeless: no border, no padding, no focus box, so writing
//    looks like reading. Its CodeMirror lives in an open shadow root, so the styles go in
//    there. ──

const EDITOR_CSS = `
.cm-editor { background: transparent !important; border: 0 !important; border-radius: 0 !important; }
.cm-editor.cm-focused { outline: none !important; }
.cm-scroller { line-height: 1.75 !important; }
.cm-content { padding: 0 !important; min-height: var(--md-editor-min-height, 12rem) !important; }
.md-h1, .md-h2, .md-h3 { font-family: var(--font-serif) !important; font-weight: 500 !important; }
.md-h1 { font-size: 1.75rem !important; line-height: 1.3 !important; }
.md-h2 { font-size: 1.375rem !important; line-height: 1.35 !important; }
.md-h3 { font-size: 1.125rem !important; }
.md-bullet { color: inherit !important; opacity: 0.6; }
`;

function styleEditor(host, tries = 0) {
    if (host.shadowRoot) {
        const style = document.createElement("style");
        style.textContent = EDITOR_CSS;
        host.shadowRoot.append(style);
    } else if (tries < 100) {
        requestAnimationFrame(() => styleEditor(host, tries + 1));
    }
}
for (const host of document.querySelectorAll("oxidt-markdown-editor [data-editor-host]")) {
    styleEditor(host);
}
