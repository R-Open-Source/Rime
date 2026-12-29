-- A scoped cursor indexes the newest state of each book. The application
-- never has a single global owner or a caller-provided namespace.
CREATE TABLE library (
    singleton INTEGER PRIMARY KEY CHECK (singleton=1),
    server TEXT NOT NULL
) STRICT;

CREATE TABLE clocks (
    space TEXT PRIMARY KEY,
    revision INTEGER NOT NULL CHECK (revision > 0)
) STRICT, WITHOUT ROWID;

CREATE TABLE books (
    space TEXT NOT NULL REFERENCES clocks(space),
    book TEXT NOT NULL,
    cursor INTEGER NOT NULL CHECK (cursor > 0),
    payload BLOB NOT NULL,
    received INTEGER NOT NULL DEFAULT 0 CHECK (received >= 0),
    PRIMARY KEY(space, book),
    UNIQUE(space, cursor)
) STRICT, WITHOUT ROWID;

CREATE TABLE records (
    space TEXT NOT NULL,
    book TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('marks','notes')),
    id TEXT NOT NULL,
    deleted INTEGER NOT NULL CHECK (deleted IN (0,1)),
    payload BLOB NOT NULL,
    PRIMARY KEY(space, book, kind, id),
    FOREIGN KEY(space, book) REFERENCES books(space, book)
) STRICT, WITHOUT ROWID;

CREATE TABLE sequences (
    space TEXT NOT NULL,
    book TEXT NOT NULL,
    device TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    PRIMARY KEY(space, book, device),
    FOREIGN KEY(space, book) REFERENCES books(space, book)
) STRICT, WITHOUT ROWID;
