-- A database is a list of typed properties, rows with one JSON value per property, and one
-- saved table view. oxidt-notes-core validates everything that is written here.

CREATE TABLE databases (
    id         uuid PRIMARY KEY,
    name       text NOT NULL,
    -- oxidt_notes_core::ViewConfig: columns, sorts and the filter.
    view       jsonb NOT NULL,
    created_at bigint NOT NULL
);

CREATE TABLE properties (
    id          uuid PRIMARY KEY,
    database_id uuid NOT NULL REFERENCES databases ON DELETE CASCADE,
    name        text NOT NULL,
    -- oxidt_notes_core::PropertyType and the config of its PropertyKind.
    type        text NOT NULL,
    config      jsonb NOT NULL,
    position    bigint NOT NULL
);
CREATE INDEX properties_database ON properties (database_id, position);

CREATE TABLE rows (
    id          uuid PRIMARY KEY,
    database_id uuid NOT NULL REFERENCES databases ON DELETE CASCADE,
    title       text NOT NULL,
    position    bigint NOT NULL,
    created_at  bigint NOT NULL,
    updated_at  bigint NOT NULL
);
CREATE INDEX rows_database ON rows (database_id, position);

-- A missing row is an empty value.
CREATE TABLE row_values (
    row_id      uuid NOT NULL REFERENCES rows ON DELETE CASCADE,
    property_id uuid NOT NULL REFERENCES properties ON DELETE CASCADE,
    value       jsonb NOT NULL,
    PRIMARY KEY (row_id, property_id)
);
