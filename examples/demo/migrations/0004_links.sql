-- Relation links. Each link is stored once, under the primary property of its pair: `row_id`
-- is a row of that property's database, `related_row_id` a row of its target. The synced side
-- of a two-way pair reads the same links the other way round. A relation's value is never in
-- `row_values`. Deleting a row, a property or a database deletes its links.

CREATE TABLE links (
    property_id    uuid NOT NULL REFERENCES properties ON DELETE CASCADE,
    row_id         uuid NOT NULL REFERENCES rows ON DELETE CASCADE,
    related_row_id uuid NOT NULL REFERENCES rows ON DELETE CASCADE,
    -- The order the links were made in.
    position       bigint NOT NULL,
    PRIMARY KEY (property_id, row_id, related_row_id)
);
CREATE INDEX links_related ON links (property_id, related_row_id);
