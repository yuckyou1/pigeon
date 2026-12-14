# Architecture decision records

These Phase 0 records are proposed. Revisit on the listed triggers and record implementation evidence as each phase accepts the decision. Add a new record for a superseding decision so the original context remains available.

| Record | Decision | Checkpoint |
| --- | --- | --- |
| [0001](0001-local-desktop-boundaries.md) | Local desktop modular monolith and typed IPC | Phase 1 native shell and capability tests |
| [0002](0002-sqlite-and-recovery.md) | Bundled SQLite, owned writes, forward migrations and recovery | Phase 1 database tests and Phase 7 restore testing |
| [0003](0003-queue-and-submission.md) | Persistent single-profile dispatch and uncertain outcome handling | Phase 4 controlled SMTP faults |
| [0004](0004-inbox-and-identity.md) | Incremental inbox sync and reviewed public OAuth connectors | Phase 5 cursor, correlation and provider gates |
| [0005](0005-secrets-and-attachments.md) | Native secret storage and managed attachment blobs | Phase 2 keyring and Phase 3 file tests |
| [0006](0006-windows-distribution.md) | Windows x64 first, native installer after acceptance | Phase 1 Windows build and Phase 8 clean install |

[Architecture](../ARCHITECTURE.md) · [Roadmap](../ROADMAP.md)
