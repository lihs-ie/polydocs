-- V004: AFTER DELETE trigger on documents to clean up documents_vec orphans.
--
-- The documents_vec vec0 virtual table has no foreign-key support, so deleting
-- a row from documents (via DELETE or FK cascade from libraries) does NOT
-- automatically remove the corresponding vec row. This leaves orphaned vector
-- entries that corrupt KNN search results.
--
-- This trigger fires after every DELETE on documents and removes the matching
-- vec row. It is idempotent: DELETE on a non-existent doc_id is a no-op.
CREATE TRIGGER IF NOT EXISTS documents_vec_ad
AFTER DELETE ON documents
BEGIN
    DELETE FROM documents_vec WHERE doc_id = OLD.id;
END;
