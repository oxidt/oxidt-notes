-- Pages, and one tree of pages and databases: a database is a page with rows, so both have
-- a parent page (none at the top level) and an icon. oxidt_notes_core::tree checks where a
-- node may go. Deleting a page deletes everything under it.

CREATE TABLE pages (
    id         uuid PRIMARY KEY,
    parent_id  uuid REFERENCES pages ON DELETE CASCADE,
    title      text NOT NULL,
    icon       text,
    -- Markdown.
    body       text NOT NULL DEFAULT '',
    created_at bigint NOT NULL
);
CREATE INDEX pages_parent ON pages (parent_id);

-- Existing databases stay at the top level.
ALTER TABLE databases
    ADD COLUMN parent_id uuid REFERENCES pages ON DELETE CASCADE,
    ADD COLUMN icon text;
CREATE INDEX databases_parent ON databases (parent_id);
