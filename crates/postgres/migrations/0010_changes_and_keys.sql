-- What changed, in the order it was committed, so an agent can ask for everything since the
-- last change it saw. Triggers write it, so no write can forget to.
CREATE TABLE changes (
    seq         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- A page, database, row, property or view; it may be gone, so no foreign key.
    node_id     uuid NOT NULL,
    kind        text NOT NULL,
    -- The database of a row, property or view.
    database_id uuid,
    -- created, changed, trashed, restored or deleted.
    action      text NOT NULL,
    title       text NOT NULL,
    actor       text NOT NULL,
    at          bigint NOT NULL
);
CREATE INDEX changes_node ON changes (node_id, seq DESC);

CREATE FUNCTION note_change() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    item   jsonb := to_jsonb(CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END);
    node   uuid := (item->>'id')::uuid;
    owner  uuid := (item->>'database_id')::uuid;
    who    text := coalesce(current_setting('oxidt_notes.actor', true), '');
    now_ms bigint := (extract(epoch FROM clock_timestamp()) * 1000)::bigint;
    act    text;
    last   changes%ROWTYPE;
    added  bigint;
BEGIN
    -- store::write holds this lock already. It keeps `seq` in commit order: without it a
    -- reader could pass a change that commits late and never see it.
    PERFORM pg_advisory_xact_lock(hashtextextended('oxidt-notes:' || current_schema(), 0));
    act := CASE
        WHEN TG_OP = 'INSERT' THEN 'created'
        WHEN TG_OP = 'DELETE' THEN 'deleted'
        WHEN item->>'deleted_at' IS NOT NULL AND to_jsonb(OLD)->>'deleted_at' IS NULL THEN 'trashed'
        WHEN item->>'deleted_at' IS NULL AND to_jsonb(OLD)->>'deleted_at' IS NOT NULL THEN 'restored'
        ELSE 'changed'
    END;
    IF act = 'deleted' THEN
        -- Gone for good: its titles go from here too.
        DELETE FROM changes WHERE node_id = node;
        -- What went with its database is said by the database's own line.
        IF owner IS NOT NULL AND NOT EXISTS (SELECT 1 FROM databases WHERE id = owner) THEN
            RETURN NULL;
        END IF;
    ELSIF act = 'changed' THEN
        -- Saves while typing are one change: the writer's last line about it moves up.
        SELECT * INTO last FROM changes WHERE node_id = node ORDER BY seq DESC LIMIT 1;
        IF last.actor = who AND last.action IN ('created', 'changed') AND last.at > now_ms - 300000 THEN
            act := last.action;
            DELETE FROM changes WHERE seq = last.seq;
        END IF;
    END IF;
    INSERT INTO changes (node_id, kind, database_id, action, title, actor, at)
    VALUES (node, TG_ARGV[0], owner, act,
        CASE WHEN act = 'deleted' THEN '' ELSE coalesce(item->>'title', item->>'name', '') END,
        who, now_ms)
    RETURNING seq INTO added;
    -- changes::KEPT
    DELETE FROM changes WHERE seq <= added - 10000;
    RETURN NULL;
END $$;

CREATE TRIGGER pages_change AFTER INSERT OR UPDATE OR DELETE ON pages
    FOR EACH ROW EXECUTE FUNCTION note_change('page');
CREATE TRIGGER databases_change AFTER INSERT OR UPDATE OR DELETE ON databases
    FOR EACH ROW EXECUTE FUNCTION note_change('database');
CREATE TRIGGER rows_change AFTER INSERT OR UPDATE OR DELETE ON rows
    FOR EACH ROW EXECUTE FUNCTION note_change('row');
CREATE TRIGGER properties_change AFTER INSERT OR UPDATE OR DELETE ON properties
    FOR EACH ROW EXECUTE FUNCTION note_change('property');
CREATE TRIGGER views_change AFTER INSERT OR UPDATE OR DELETE ON views
    FOR EACH ROW EXECUTE FUNCTION note_change('view');

-- What a create with a key made, so the same create sent again returns it instead of making
-- another. Written with it, in one transaction.
CREATE TABLE create_keys (
    actor      text NOT NULL,
    key        text NOT NULL,
    -- A tag of everything asked for: the same key for something else is refused.
    request    text NOT NULL,
    node_id    uuid NOT NULL,
    created_at bigint NOT NULL,
    PRIMARY KEY (actor, key)
);
