# Contributing to Pigeon

See [Development setup](docs/DEVELOPMENT.md) for the Windows toolchain and runnable checks. Discuss significant changes to storage, permissions, or provider behavior in an issue or an [architecture decision record](docs/decisions/README.md).

- Keep privileged operations in Rust behind named Tauri commands. Expand capabilities only for a supported application action with a corresponding permission check.
- Add forward-only SQLite migrations. Keep applied migrations byte-equivalent except for line-ending normalization. Test that a failed migration preserves the previous state.
- Use reserved example domains and synthetic test data. Keep real recipients, mail, passwords, proposals, local profiles, and diagnostic logs outside Git.
- Run the documented checks. Describe behavior verified in an actual Windows application separately from browser fixture tests. Before submitting, review the change set for private data and secrets.

The original MIT license applies to this repository. [License](LICENSE) · [Code of conduct](CODE_OF_CONDUCT.md) · [Vulnerability disclosure](SECURITY.md)
