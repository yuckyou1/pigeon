# 0002 · SQLite durability and migrations

**Status** Proposed · 2026-12-10

**Context** Campaign, recipient, queue and audit changes need atomic commits. Users need a portable archive and reliable upgrades.

**Decision** Use bundled SQLite with `rusqlite`, one owned write path, foreign keys, patched WAL and full synchronous commits. Embed forward-only versioned/checksummed migrations, commit the history and migration together, and refuse writes on drift or a future version. Use the backup API and staged restore. A restored profile starts with dispatch suspended.

**Alternatives** A system SQLite build reduces bundled bytes but differs across targets and can expose unpatched behavior. Separate files and queues add cross-store partial failure. SQLx offers async pooling at the cost of a broader dependency and build surface for this local workload.

**Consequences and revisit** Persisted writes and backups may affect storage latency. Checkpoint and profile performance before adding pooling or relaxing durability. Revisit if slow writes harm realistic workloads and measurable risks remain controlled. [Data model](../DATA_MODEL.md)
