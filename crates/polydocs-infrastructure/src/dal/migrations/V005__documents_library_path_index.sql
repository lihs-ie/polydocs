-- V005: Composite index on documents (library, path) to speed up
-- delete_by_path (WHERE library = ? AND path = ?) and
-- list_document_paths_by_library (WHERE library = ? with DISTINCT path).
-- The existing uq_documents_chunk on (library, path, chunk_index) is not
-- used by SQLite's query planner for two-column prefix scans.
CREATE INDEX IF NOT EXISTS idx_documents_library_path
ON documents (library, path);
