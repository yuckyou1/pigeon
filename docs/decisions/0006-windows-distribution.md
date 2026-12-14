# 0006 · Windows-first packaging

**Status** Proposed · 2026-12-10

**Context** The first users need a downloadable setup program and mainstream Windows support. Additional operating systems have different webviews, dependencies and signing requirements.

**Decision** Test a Windows x64 Tauri build first and target an NSIS installer with Evergreen WebView2 for release. Keep release, signing and installer publication behind acceptance. Preserve platform-neutral Rust interfaces and test native behavior for each later target.

**Alternatives** MSI can improve enterprise deployment but adds WiX and separate installation checks. A portable executable still depends on runtime availability and provides less guidance for upgrades and uninstall.

**Consequences and revisit** Define the minimum supported Windows release, signing owner and compatible Windows file version before distribution. Revisit MSI and offline WebView2 packaging with demonstrated pilot demand. [Architecture](../ARCHITECTURE.md#windows-distribution-and-portability)
