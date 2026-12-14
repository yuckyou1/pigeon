CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    checksum TEXT NOT NULL,
    applied_at_ms INTEGER NOT NULL
) STRICT;

CREATE TABLE workspace_preferences (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    theme TEXT NOT NULL CHECK (theme IN ('system', 'light', 'dark')),
    updated_at_ms INTEGER NOT NULL
) STRICT;

INSERT INTO workspace_preferences (id, theme, updated_at_ms)
VALUES (1, 'system', CAST(unixepoch('subsec') * 1000 AS INTEGER));
