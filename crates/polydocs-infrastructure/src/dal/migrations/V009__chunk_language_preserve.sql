-- Snippet-centric retrieval (Phase 2): preserve each chunk's source language
-- and whether it is a standalone code snippet, so snippets are retrievable with
-- their language as metadata.
--
-- `language` is the verbatim fence/directive language (e.g. 'rust'), NULL for
-- prose chunks and for code without a language tag. `is_code` is 1 for code
-- snippets and 0 for prose. These are metadata columns only; they are NOT
-- full-text-searched, so `documents_fts` is deliberately left untouched (no FTS
-- rebuild here).
ALTER TABLE documents ADD COLUMN language TEXT;
ALTER TABLE documents ADD COLUMN is_code INTEGER NOT NULL DEFAULT 0;

-- Existing rows backfill via the column defaults: language = NULL, is_code = 0
-- (every pre-Phase-2 row is treated as prose). No explicit UPDATE is required.
