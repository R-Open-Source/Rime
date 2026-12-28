PRAGMA journal_mode=WAL;
PRAGMA synchronous=FULL;
PRAGMA foreign_keys=ON;
PRAGMA temp_store=FILE;
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,val TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS books(
  id TEXT PRIMARY KEY, title TEXT NOT NULL, format TEXT NOT NULL, bytes INTEGER NOT NULL,
  parts INTEGER NOT NULL,part INTEGER NOT NULL DEFAULT 0,off INTEGER NOT NULL DEFAULT 0,
  revision INTEGER NOT NULL DEFAULT 0, seq INTEGER NOT NULL DEFAULT 0, dirty INTEGER NOT NULL DEFAULT 0,
  remote_part INTEGER,remote_off INTEGER,touched REAL NOT NULL DEFAULT(unixepoch('subsec'))
);
CREATE TABLE IF NOT EXISTS sections(
  book TEXT NOT NULL REFERENCES books(id), n INTEGER NOT NULL, label TEXT NOT NULL,
  body TEXT,entry INTEGER,PRIMARY KEY(book,n)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS marks(
  id TEXT PRIMARY KEY,book TEXT NOT NULL REFERENCES books(id),part INTEGER NOT NULL,off INTEGER NOT NULL,
  label TEXT NOT NULL,deleted INTEGER NOT NULL DEFAULT 0,dirty INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS book_marks ON marks(book,part,off);
CREATE TABLE IF NOT EXISTS outbox(book TEXT PRIMARY KEY REFERENCES books(id),payload TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS uploaded(book TEXT PRIMARY KEY REFERENCES books(id));
-- A page fraction describes a specific layout. The portable anchor remains part/off.
CREATE TABLE IF NOT EXISTS views(
  book TEXT PRIMARY KEY REFERENCES books(id), part INTEGER NOT NULL, off INTEGER NOT NULL,
  fraction REAL NOT NULL CHECK(fraction BETWEEN 0 AND 1)
);

-- One row per edited or remotely trashed book. A new device can restore a
-- remote entry without first downloading every discarded comic.
CREATE TABLE IF NOT EXISTS shelf(
  book TEXT PRIMARY KEY,
  title TEXT, title_version INTEGER NOT NULL DEFAULT 0, title_dirty INTEGER NOT NULL DEFAULT 0,
  trashed INTEGER NOT NULL DEFAULT 0, trash_version INTEGER NOT NULL DEFAULT 0,
  trash_dirty INTEGER NOT NULL DEFAULT 0, remote_meta TEXT,
  changed REAL NOT NULL DEFAULT(unixepoch('subsec'))
);

-- Keep an unacknowledged edit separate from the current desired value. An
-- offline undo can then follow a deletion whose response was lost.
CREATE TABLE IF NOT EXISTS shelf_outbox(
  book TEXT NOT NULL REFERENCES shelf(book), field TEXT NOT NULL,
  payload TEXT NOT NULL, PRIMARY KEY(book,field)
) WITHOUT ROWID;

-- An edit creates a fresh ID and retires the previous ID atomically.
-- A retry or a late replica cannot bring a deleted note back.
CREATE TABLE IF NOT EXISTS annotations(
  book TEXT NOT NULL REFERENCES books(id),
  id TEXT NOT NULL, payload TEXT NOT NULL, excerpt TEXT NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0, dirty INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (book,id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS pending_annotations ON annotations(book, dirty);
