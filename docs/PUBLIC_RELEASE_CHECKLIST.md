# Public Windows beta checklist

## Source and verification

- Build from the exact reviewed commit using the locked dependency graphs and pinned Windows toolchain. Keep the existing MIT license and dependency notices. Review the two lockfile diffs and make the exact corresponding MPL-covered upstream source available with any public binary distribution.
- Run `pnpm typecheck`, `pnpm lint`, `pnpm test`, and Playwright on the built UI. Run Rust formatting, strict Clippy, the full release test suite, and native synthetic workflow evidence. Distinguish browser previews, controlled loopback acceptance, and live provider results.
- Verify upgrading a synthetic previous-schema workspace preserves contacts, accounts, templates, prepared revisions, attachments, and follow-up state. Keep a pre-upgrade backup and matching previous build. Follow the private recovery process in [Installation](INSTALLATION.md).
- Review private data, fixture flags, and source paths in the candidate source tree and the full proposed public history. Start a sanitized snapshot from reviewed public ancestry. Keep real mailbox data, local reports and private development commits outside that ancestry.

## Packaging and distribution

- Build unsigned Windows x64 artifacts in PowerShell 7 with `./scripts/windows-release.ps1`. Retain the NSIS installer, standalone executable, notices, SHA-256 manifest and artifact scan together. Verify the unpacked or installed executable matches the scanned standalone build.
- Test on a separate physical Windows x64 machine. Confirm prerequisites, empty workspace, onboarding, a synthetic campaign, restart, upgrade and uninstall. Record the actual Windows version, WebView2 version, result and artifact hashes. [Physical-machine checklist](CLEAN_WINDOWS_ACCEPTANCE.md)
- Confirm the distribution name and publisher policy with the owner. Document that the installer is unsigned and can be blocked by Windows policy. Preserve the existing app identifier. [Name review](BRAND_NAME_REVIEW.md)
- Review the exact sanitized branch, commit, version, release notes, known limitations, dependencies, public assets and installer checksums with the owner. Obtain approval before a branch push or hosted workflow trigger that changes the repository.
- Require successful hosted checks and the remaining distribution gates before creating the GitHub release. Obtain separate approval before uploading installers, changing visibility or posting announcements. [Readiness decision](PUBLIC_BETA_READINESS.md)
