-- Preserve immutable import metadata, content IDs, positions and bookmarks.
ALTER TABLE books ADD COLUMN shelf jsonb NOT NULL DEFAULT '{}'::jsonb;
