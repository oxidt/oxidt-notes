-- Several views per database. Each database keeps its one saved view as its first "Table"
-- view, and `databases.view` goes: views are only read from here. A database always has at
-- least one view; the app refuses to delete the last.

CREATE TABLE views (
    id          uuid PRIMARY KEY,
    database_id uuid NOT NULL REFERENCES databases ON DELETE CASCADE,
    name        text NOT NULL,
    -- oxidt_notes_core::ViewType.
    type        text NOT NULL,
    -- oxidt_notes_core::ViewConfig: columns, sorts, filter, grouping and card properties.
    config      jsonb NOT NULL,
    position    bigint NOT NULL
);
CREATE INDEX views_database ON views (database_id, position);

INSERT INTO views (id, database_id, name, type, config, position)
SELECT gen_random_uuid(), id, 'Table', 'table', view, 0 FROM databases;

ALTER TABLE databases DROP COLUMN view;
