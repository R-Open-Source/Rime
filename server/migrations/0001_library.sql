-- Reign v3 provisions a separate PostgreSQL database for each generation.
-- Insert the singleton only in this migration. A missing row on restart is a failure.
CREATE TABLE library (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    server TEXT NOT NULL,
    snapshot TEXT NOT NULL
);
INSERT INTO library VALUES (1, gen_random_uuid()::text, gen_random_uuid()::text);

CREATE TABLE clocks (
    space TEXT PRIMARY KEY,
    revision BIGINT NOT NULL CHECK (revision > 0)
);
CREATE TABLE books (
    space TEXT NOT NULL REFERENCES clocks(space),
    book TEXT NOT NULL,
    cursor BIGINT NOT NULL CHECK (cursor > 0),
    payload BYTEA NOT NULL,
    received BIGINT NOT NULL DEFAULT 0 CHECK (received >= 0),
    PRIMARY KEY (space, book),
    UNIQUE (space, cursor)
);
CREATE TABLE records (
    space TEXT NOT NULL,
    book TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('marks','notes')),
    id TEXT COLLATE "C" NOT NULL,
    deleted BOOLEAN NOT NULL,
    payload BYTEA NOT NULL,
    PRIMARY KEY (space, book, kind, id),
    FOREIGN KEY (space, book) REFERENCES books(space, book)
);
CREATE TABLE sequences (
    space TEXT NOT NULL,
    book TEXT NOT NULL,
    device TEXT NOT NULL,
    seq BIGINT NOT NULL CHECK (seq > 0),
    PRIMARY KEY (space, book, device),
    FOREIGN KEY (space, book) REFERENCES books(space, book)
);
CREATE TABLE receipts (
    space TEXT NOT NULL REFERENCES clocks(space),
    operation TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    response BYTEA NOT NULL,
    expires BIGINT NOT NULL,
    PRIMARY KEY (space, operation)
);
CREATE INDEX expiring_receipts ON receipts(space, expires);
