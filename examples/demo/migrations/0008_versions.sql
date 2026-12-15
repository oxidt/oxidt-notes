-- Version history of pages and rows (oxidt_notes_core::history). Pages and rows that exist
-- already have none yet: their next save makes the first.
CREATE TABLE versions (
    id            uuid PRIMARY KEY,
    -- A page or a row; either table, so no foreign key. Purged with its page or row.
    node_id       uuid NOT NULL,
    kind          text NOT NULL,
    title         text NOT NULL,
    body          text NOT NULL,
    -- A row's typed values and the properties it had (history::RowSnapshot); null for a page.
    vals          jsonb,
    actor         text NOT NULL,
    -- The version's first save; later saves by the same actor within five minutes fold in.
    created_at    bigint NOT NULL,
    updated_at    bigint NOT NULL,
    restored_from uuid
);
CREATE INDEX versions_node ON versions (node_id, created_at DESC, id DESC);
