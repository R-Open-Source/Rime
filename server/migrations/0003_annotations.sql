CREATE TABLE annotations (
    book text NOT NULL REFERENCES books(id),
    annotation_id text COLLATE "C" NOT NULL,
    body jsonb NOT NULL,
    PRIMARY KEY(book, annotation_id)
);
