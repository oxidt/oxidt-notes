-- A row has a Markdown body, written like a page's.
ALTER TABLE rows ADD COLUMN body text NOT NULL DEFAULT '';
