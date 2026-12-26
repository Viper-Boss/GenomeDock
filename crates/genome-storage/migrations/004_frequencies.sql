-- Aggregate public allele counts only. A changed panel has a new content ID.
CREATE TABLE population_panels (
    id TEXT PRIMARY KEY NOT NULL,
    data TEXT NOT NULL,
    imported_at TEXT NOT NULL
);
