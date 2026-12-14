# 0005 · Credentials and managed attachments

**Status** Proposed · 2026-12-10

**Context** A campaign may outlive the original file location. Credentials and private files need constrained access and independent lifecycles.

**Decision** Store secrets in the selected OS keyring and opaque account references in SQLite. Stage selected attachments into app-owned content-addressed files, hash and verify them, and track references in SQLite. Back up referenced files and database contents together without credentials. Recover partial cross-store operations through recorded slot states or orphan cleanup.

**Alternatives** Referencing original paths saves disk but can silently change an approved payload. SQLite BLOB storage simplifies some atomicity but increases database and snapshot size. Storing passwords in app-owned files requires a separate protected key lifecycle.

**Consequences and revisit** An unavailable keyring blocks network operations. Filesystem and keyring updates require compensating actions around DB commits. Test crashes, missing blobs and cleanup. Review large attachment limits and backup storage when pilot workload is known. [Security](../SECURITY.md)
