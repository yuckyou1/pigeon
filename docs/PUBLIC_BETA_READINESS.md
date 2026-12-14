# Pigeon public beta readiness

The proposed release is `v0.2.0-beta.1` for Windows x64. The verified upgrade baseline is `0.1.2-beta.2`. Its native pilot verified a personal Gmail app password, three personalized SMTP submissions, recipient-reported arrival, a real correlated reply, selective follow-up cancellation, and restart persistence. An independent checksum of the recipient’s downloaded PDF remains outstanding. Those results apply to the baseline build.

The unchanged baseline passed a fresh TypeScript and ESLint run, nine Vitest tests, and thirteen Playwright tests. Its archived release verification recorded 80 passing Rust tests and five opt-in benchmarks. The baseline installer was 7.65 MiB, installed files were 23.44 MiB, and the first window appeared after 687 ms on the verification workstation.

## Candidate verification

The candidate passed TypeScript, ESLint, 11 Vitest tests, 18 Playwright tests, and 87 Rust tests in each of the production and all-features profiles. Both Rust runs excluded five opt-in benchmarks. Separate runs verified import and campaign preparation with 50,000 synthetic records. Strict Clippy passed for both feature profiles.

The prior and upgraded QA executables opened the same isolated synthetic workspace. The schema 9 to 10 migration preserved the existing records and attachment, including 8 contacts, 2 accounts, 2 template versions, 2 frozen campaign revisions, 17 delivery jobs, 9 follow-ups, and one lead. A second upgrade launch matched the record digest and left dispatch suspended. Separate migration and rollback tests cover existing signatures, preference preservation and migration idempotency.

The isolated Windows workflow imported synthetic contacts, saved branding and a sender signature, prepared personalized email and a two-step follow-up sequence, and submitted seven initial messages and four eligible follow-ups to the loopback SMTP server. Independent parsing of captured messages verified the inline PNG and separate PDF bytes. A human reply correlated to the original send and stopped that recipient’s follow-ups. The run also verified handling of automatic replies, opt-outs, bounces, ambiguous replies and a temporary mailbox outage. Inbox history, the linked lead and suspended dispatch survived restart. The synthetic run recorded zero external submissions.

The unsigned Windows x64 installer is 7.89 MiB. Its extracted application files, including the uninstaller and license notices, total 24.23 MiB. The unpacked executable matches the standalone executable byte for byte. The artifact scan found zero known fixture or local-path markers in either binary and the extracted installer files. These package checks were performed without executing setup. [Installation and recovery](INSTALLATION.md) · [Security findings](SECURITY_FINDINGS.md)

## Decisions

| Stage | Decision | Evidence or remaining condition |
| --- | --- | --- |
| Existing supervised internal use | Go for the verified baseline and previously approved workflow | Live Gmail pilot completed on the baseline. Dispatch remains under operator control. |
| Upgraded internal use | Go for supervised synthetic evaluation. Live use pending. | Verify the exact received layout and reply behavior under a separately approved controlled delivery before moving the existing pilot. |
| Public source publication | Owner decision required | Review the sanitized snapshot, distribution name, and bundled dependency notices before approving a source push. |
| Public Windows beta distribution | No-go | Requires clean physical Windows acceptance, hosted CI, a public distribution name and publisher decision, and owner distribution approval. |
| Stable public release | No-go | Requires successful beta distribution, provider and recovery evidence, and a separate stability review. |

## Public blockers

| Blocker | Severity | Evidence and action | Responsible party | Blocks |
| --- | --- | --- | --- | --- |
| Similar outreach product named Pigeon | High | A vendor already advertises a similarly named outreach beta. Review the intended markets and choose the public naming policy before distribution. [Name review](BRAND_NAME_REVIEW.md) | Owner and naming reviewer | Public identity and binary distribution |
| Hosted workflow execution | High | The Windows workflow is prepared locally. The approved public branch must run successfully on GitHub before hosted verification can be claimed. | Owner approval, then release maintainer | Public binary and stable release |
| Separate physical Windows installation | High | The dedicated clean-machine test requires an available physical Windows x64 computer. [Clean Windows acceptance](CLEAN_WINDOWS_ACCEPTANCE.md) | Owner provides machine, then release maintainer | Public binary and stable release |
| Unsigned publisher and device policy | High | Candidate setup is unsigned. Decide where unsigned beta distribution is acceptable and verify the actual install experience. [Installation](INSTALLATION.md) | Owner and device administrator | Binary distribution |
| Live visual rendering and recipient PDF integrity | Medium | The upgraded rendered layout and received PDF need an authorized test in receiving clients. The previous Gmail pilot verifies a different build. [Compatibility](EMAIL_RENDERING_COMPATIBILITY.md) | Owner authorizes test destinations, then pilot operators | Upgraded live acceptance and stable release |

Publication requires explicit approval. [Release checklist](PUBLIC_RELEASE_CHECKLIST.md) · [Release notes](BETA_RELEASE_NOTES.md) · [Known limitations](KNOWN_LIMITATIONS.md)
