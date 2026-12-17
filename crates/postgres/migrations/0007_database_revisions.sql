-- Databases get the stale-edit token rows and pages have: renaming, a new icon or a move adds
-- one, and a rename that names an older revision is refused without writing.
ALTER TABLE databases ADD COLUMN revision bigint NOT NULL DEFAULT 0;
