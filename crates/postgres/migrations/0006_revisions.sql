-- A stale-edit token for rows and pages: every write to a row (title, values, links, body)
-- or to a page (title, icon, body, place) adds one. A write that names an older revision is
-- refused without writing.
ALTER TABLE rows ADD COLUMN revision bigint NOT NULL DEFAULT 0;
ALTER TABLE pages ADD COLUMN revision bigint NOT NULL DEFAULT 0;
