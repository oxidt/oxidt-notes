-- Trash: a delete moves a page, database or row (with the page's active descendants) to the
-- trash as one batch, `trash_root_id`, that restores or is purged as one. Nothing existing is
-- trashed. Ordinary reads see only rows where `deleted_at` is null (and, for rows, whose
-- database is not trashed).
ALTER TABLE pages ADD COLUMN deleted_at bigint, ADD COLUMN trash_root_id uuid;
ALTER TABLE databases ADD COLUMN deleted_at bigint, ADD COLUMN trash_root_id uuid;
ALTER TABLE rows ADD COLUMN deleted_at bigint, ADD COLUMN trash_root_id uuid;
CREATE INDEX pages_trash ON pages (trash_root_id) WHERE trash_root_id IS NOT NULL;
CREATE INDEX databases_trash ON databases (trash_root_id) WHERE trash_root_id IS NOT NULL;
CREATE INDEX rows_trash ON rows (trash_root_id) WHERE trash_root_id IS NOT NULL;
-- Rows ordinary reads see: not trashed, in a database that is not trashed. `SELECT *` is
-- fixed when the view is made: a migration adding a `rows` column must recreate it.
CREATE VIEW active_rows AS
    SELECT r.* FROM rows r JOIN databases d ON d.id = r.database_id
    WHERE r.deleted_at IS NULL AND d.deleted_at IS NULL;
