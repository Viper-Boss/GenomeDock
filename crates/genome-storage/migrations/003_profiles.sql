-- Local research only. Unregistering a source must never rebind a profile by path.
CREATE TABLE personal_profiles (
    id TEXT PRIMARY KEY NOT NULL,
    alias TEXT NOT NULL UNIQUE COLLATE NOCASE,
    vcf TEXT NOT NULL UNIQUE,
    reference_id TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    consent_at TEXT,
    created_at TEXT NOT NULL
);
CREATE TABLE personal_notes (
    profile TEXT NOT NULL REFERENCES personal_profiles(id) ON DELETE CASCADE,
    target TEXT NOT NULL,
    body TEXT NOT NULL,
    favorite INTEGER NOT NULL CHECK(favorite IN (0,1)),
    updated TEXT NOT NULL,
    PRIMARY KEY(profile, target)
);
