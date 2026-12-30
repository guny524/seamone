CREATE TABLE recording_context (
    recording_id TEXT PRIMARY KEY REFERENCES recordings(id),
    kind TEXT NOT NULL CHECK (kind IN ('file','recording','dictation')),
    saved_at INTEGER NOT NULL DEFAULT (unixepoch()),
    transcript TEXT,
    target_app TEXT,
    field_draft TEXT,
    CHECK (kind = 'dictation' OR (transcript IS NULL AND target_app IS NULL AND field_draft IS NULL))
);
CREATE TABLE cleanup_labels (
    recording_id TEXT PRIMARY KEY REFERENCES recording_context(recording_id),
    recording_revision INTEGER NOT NULL CHECK (recording_revision > 0),
    revision INTEGER NOT NULL CHECK (revision > 0),
    original TEXT NOT NULL,
    edited TEXT NOT NULL,
    confirmed INTEGER NOT NULL CHECK (confirmed IN (0,1))
);
CREATE TABLE cleanup_sources (
    recording_id TEXT NOT NULL REFERENCES cleanup_labels(recording_id),
    segment_id TEXT NOT NULL REFERENCES segments(id),
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (recording_id, segment_id)
);
PRAGMA user_version = 6;
