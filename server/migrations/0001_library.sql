-- One private library per deployment. Write ordering is per library, never client time.
CREATE TABLE library (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    server_id text NOT NULL,
    clock bigint NOT NULL DEFAULT 0
);
CREATE TABLE books (
    id text PRIMARY KEY,
    meta jsonb NOT NULL,
    ready boolean NOT NULL DEFAULT false,
    cursor_id bigint NOT NULL DEFAULT 0,
    revision bigint NOT NULL DEFAULT 0,
    location jsonb NOT NULL DEFAULT '{"part":0,"offset":0}'
);
CREATE INDEX shelf_changes ON books(cursor_id);
CREATE TABLE devices (
    book text REFERENCES books(id),
    device text NOT NULL,
    seq bigint NOT NULL,
    location jsonb NOT NULL,
    PRIMARY KEY(book,device)
);
CREATE TABLE receipts(
    operation text PRIMARY KEY,
    book text REFERENCES books(id),
    request jsonb NOT NULL,
    response jsonb NOT NULL
);
CREATE TABLE marks (
    book text REFERENCES books(id),
    mark_id text NOT NULL,
    body jsonb NOT NULL,
    PRIMARY KEY(book,mark_id)
);
