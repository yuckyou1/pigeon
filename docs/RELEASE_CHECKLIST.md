# Windows release checklist

Pigeon’s final internal candidate is `0.1.2-beta.2`. The verified Phase 7.1 baseline is `0.1.1-dev`. [Baseline evidence](PHASE_7_1_REPORT.md) · [Beta release notes](BETA_RELEASE_NOTES.md)

## Verified locally

- Original MIT license and pre-Phase 7 Git history preserved. Phase 6 checkpoint `156506c` remains local. Previous acceptance artifact checksums matched.
- Ordinary Windows production executable built with the frontend embedded. Fixture-only environment variables, selected files and controlled startup inputs were absent from that binary. Controlled tests used a separate release-profile fixture binary.
- Tauri generated the NSIS candidate. Both binary and installer SHA-256 were recorded and Authenticode reported `NotSigned`.
- Per-user setup installed to a custom directory on the development host. The registered display and file version, shortcut target, icon reference and installed binary hash matched the candidate. Same-version reinstall succeeded. Normal uninstall removed application files, registration and shortcut and preserved the existing workspace database byte-for-byte.
- The installer-launched executable loaded its WebView. The first installed smoke stopped at an overly broad zero-TCP expectation for a manually initiated navigation probe. A corrected smoke of the identical production bytes passed route, IPC, layout, theme and restart checks. The observed TCP behavior remains recorded in the security findings.
- The Windows workflow uses locked dependencies, pinned Actions and read-only permissions. It builds unsigned artifacts and uploads the checksum manifest. Hosted execution requires an authorized push and a draft PR or eligible dispatch.

## Before a controlled pilot

- [ ] Record separate approval for the exact build, mailbox connection, internal test recipients and submissions, and any follow-up. [Internal mailbox test](INTERNAL_MAILBOX_TEST_PLAN.md)
- [ ] Complete authorized real-provider smoke and a temporary restore in the pilot environment. Confirm TLS, successful SMTP and IMAP account verification, fresh coverage, emergency stop and uncertainty reconciliation.
- [ ] Use an encrypted endpoint and private backup storage. Confirm the operator understands the plaintext warning and limits of SMTP and IMAP.
- [ ] Review residual audit findings and the known large-workspace response times. Assign an operator and incident owner. [Pilot runbook](PILOT_RUNBOOK.md)

## Before publishing a beta

- [ ] On a separate physical Windows x64 machine, verify clean installation with no prior Pigeon or developer toolchain, including the required WebView2 prerequisite path. [Portable acceptance checklist](CLEAN_WINDOWS_ACCEPTANCE.md)
- [ ] Verify version-changing upgrade, user data retention, normal removal, and any explicit data-removal path using a disposable user and synthetic workspace. Validate Start Menu launch and displayed icon in clean Windows.
- [ ] Run hosted draft PR CI after explicit publication approval and verify its checksum manifest. Review the proposed public branch and its commit ancestry.
- [ ] Confirm the private disclosure channel and release owner. Package matching MPL source and preserve required licenses. Review the public name and publisher authentication policy. [Third-party notices](../THIRD_PARTY_NOTICES.md) · [Name review](BRAND_NAME_REVIEW.md)
- [ ] Obtain owner approval for release scope, signing and distribution channel. Review SmartScreen and managed device experience. Budget or purchase requires explicit approval. [Windows installation](INSTALLATION.md)

## Before a stable release

- [ ] Complete the approved pilot and disposition high-impact incidents.
- [ ] Review Windows version, device policy, fresh install, upgrade and signed release compatibility. Document recovery and support ownership.
- [ ] Finish screen-reader, focus, contrast and native display-scaling verification. Reassess production performance thresholds and backup confidentiality for the expected data classification.
- [ ] Confirm verified provider coverage and acceptable security, privacy and operational limits for the stable audience.
