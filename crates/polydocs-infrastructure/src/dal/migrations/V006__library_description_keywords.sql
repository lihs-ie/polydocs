-- Add discovery metadata to libraries so agents can disambiguate libraries via
-- the list_libraries tool (findings #11/#19). `description` mirrors the preset
-- one-line summary (nullable: a library may have none). `keywords` is stored as
-- a JSON array text column rather than a delimited string so that arbitrary
-- keyword content (including commas/spaces) is preserved unambiguously and the
-- stored order is round-tripped exactly; it defaults to the empty JSON array.
ALTER TABLE libraries
ADD COLUMN description TEXT;

ALTER TABLE libraries
ADD COLUMN keywords TEXT NOT NULL DEFAULT '[]';
