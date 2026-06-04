-- Finding #4: index extracted function signatures in FTS5 so a keyword search
-- for an exact identifier (e.g. `spawn_blocking`) hits a chunk even when that
-- identifier appears ONLY in the signature and never in the prose `content`.
--
-- `documents.function_signatures` stores a JSON array of signature strings (or
-- NULL when none were extracted). We add a dedicated `function_signatures` FTS
-- column rather than concatenating into `content` so prose BM25 ranking is not
-- diluted by signature noise, and we project the JSON to a space-joined text via
-- the triggers below.
--
-- `documents_fts` is an external-content table (content='documents'). FTS5 only
-- re-reads the content table for the 'rebuild' / 'integrity-check' commands,
-- neither of which this codebase ever issues: the three triggers below are the
-- sole writers and pass every column value explicitly, so the projected
-- signature text (not the raw JSON in documents.function_signatures) is what the
-- index stores. The virtual table must be dropped and recreated because FTS5
-- does not support ALTER TABLE ADD COLUMN.

DROP TRIGGER IF EXISTS documents_ai;
DROP TRIGGER IF EXISTS documents_au;
DROP TRIGGER IF EXISTS documents_ad;
DROP TABLE IF EXISTS documents_fts;

CREATE VIRTUAL TABLE documents_fts
USING fts5(
    title,
    content,
    function_signatures,
    library UNINDEXED,
    doc_id  UNINDEXED,
    content='documents',
    content_rowid='id'
);

CREATE TRIGGER documents_ai
AFTER INSERT ON documents
BEGIN
    INSERT INTO documents_fts(rowid, title, content, function_signatures, library, doc_id)
    VALUES (
        new.id,
        new.title,
        new.content,
        (SELECT COALESCE(group_concat(value, ' '), '')
         FROM json_each(CASE WHEN new.function_signatures IS NULL
                             THEN '[]'
                             ELSE new.function_signatures END)),
        new.library,
        new.id
    );
END;

CREATE TRIGGER documents_ad
AFTER DELETE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, function_signatures, library, doc_id)
    VALUES (
        'delete',
        old.id,
        old.title,
        old.content,
        (SELECT COALESCE(group_concat(value, ' '), '')
         FROM json_each(CASE WHEN old.function_signatures IS NULL
                             THEN '[]'
                             ELSE old.function_signatures END)),
        old.library,
        old.id
    );
END;

CREATE TRIGGER documents_au
AFTER UPDATE ON documents
BEGIN
    INSERT INTO documents_fts(documents_fts, rowid, title, content, function_signatures, library, doc_id)
    VALUES (
        'delete',
        old.id,
        old.title,
        old.content,
        (SELECT COALESCE(group_concat(value, ' '), '')
         FROM json_each(CASE WHEN old.function_signatures IS NULL
                             THEN '[]'
                             ELSE old.function_signatures END)),
        old.library,
        old.id
    );
    INSERT INTO documents_fts(rowid, title, content, function_signatures, library, doc_id)
    VALUES (
        new.id,
        new.title,
        new.content,
        (SELECT COALESCE(group_concat(value, ' '), '')
         FROM json_each(CASE WHEN new.function_signatures IS NULL
                             THEN '[]'
                             ELSE new.function_signatures END)),
        new.library,
        new.id
    );
END;

-- Backfill the rebuilt FTS index from documents that pre-date this migration,
-- projecting their stored signatures the same way the triggers do.
INSERT INTO documents_fts(rowid, title, content, function_signatures, library, doc_id)
SELECT
    d.id,
    d.title,
    d.content,
    (SELECT COALESCE(group_concat(value, ' '), '')
     FROM json_each(CASE WHEN d.function_signatures IS NULL
                         THEN '[]'
                         ELSE d.function_signatures END)),
    d.library,
    d.id
FROM documents d;
