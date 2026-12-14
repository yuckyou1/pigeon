# 0001 · Local desktop runtime and IPC

**Status** Proposed · 2026-12-10

**Context** A desktop operator needs to work offline and use their existing mail provider. One process can serve one active workspace. The renderer handles user-controlled and externally sourced data.

**Decision** Use Tauri v2, bundled React, and a modular Rust monolith. Treat the renderer as untrusted, own privileged operations in Rust services, and expose typed, allowlisted Tauri commands scoped to the main window. Keep the app usable without a Pigeon service.

**Alternatives** Electron bundles its browser engine and supports a wider range of web APIs at a packaging and memory cost. A locally hosted web server adds a port and its own auth boundary. A hosted API would add an ongoing privacy and availability dependency.

**Consequences and revisit** Native dependencies and webview behavior vary by OS. Prove Windows bootstrap and IPC denials. Revisit desktop boundary choices if the core UX requires a missing webview capability and the native workaround is impractical. [Architecture](../ARCHITECTURE.md)
