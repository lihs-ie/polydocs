ALTER TABLE libraries
ADD COLUMN display_name TEXT NOT NULL DEFAULT '';

UPDATE libraries
SET display_name = name
WHERE display_name = '';

CREATE TRIGGER IF NOT EXISTS libraries_display_name_not_empty_insert
BEFORE INSERT ON libraries
WHEN trim(new.display_name) = ''
BEGIN
    SELECT RAISE(ABORT, 'libraries.display_name must not be empty');
END;

CREATE TRIGGER IF NOT EXISTS libraries_display_name_not_empty_update
BEFORE UPDATE OF display_name ON libraries
WHEN trim(new.display_name) = ''
BEGIN
    SELECT RAISE(ABORT, 'libraries.display_name must not be empty');
END;
