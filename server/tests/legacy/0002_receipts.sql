-- Rotate only this value on restore. The server name remains stable so that
-- a restored personal library cannot be mistaken for a different account.
ALTER TABLE library ADD COLUMN snapshot TEXT;

-- A receipt and the corresponding progress write commit together.
CREATE TABLE receipts (
    space TEXT NOT NULL,
    operation TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    response BLOB NOT NULL,
    expires INTEGER NOT NULL,
    PRIMARY KEY(space, operation)
) STRICT, WITHOUT ROWID;
CREATE INDEX expiring_receipts ON receipts(space, expires);
