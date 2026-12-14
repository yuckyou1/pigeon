# Pigeon Phase 7.1 release-blocker report

Windows x64 internal candidate `0.1.1-dev` · 10 December 2026

| Readiness target | Decision | Conditions |
| --- | --- | --- |
| Internal mailbox verification | **CONDITIONAL GO** | Owner approval for a dedicated compatible mailbox and organization-owned test recipients. Use a protected test device and agree on the sending cap before provider checks. |
| Controlled pilot | **CONDITIONAL GO** | Satisfy the mailbox check first. Confirm recipient eligibility, opt-out handling, protected backup storage and operator supervision. Start with follow-ups disabled. |
| Public GitHub beta | **NO-GO** | Clean-host installation, hosted CI, software-name disposition, and redistribution and unsigned-distribution approval are open. |
| Stable production | **NO-GO** | A successful authorized pilot, clean installation coverage, supported provider evidence and stable release policy remain outstanding. |

## Baseline and local checkpoint

Verified all 217 pre-Phase 7 artifacts, all 114 Phase 7 artifacts, and all 200 retained Phase 7 source fingerprints. The ordinary Phase 7 executable and NSIS candidate matched their recorded SHA-256 hashes. Baseline evidence records 75 Rust, nine Vitest and ten Playwright tests, 35 synthetic native scenarios, zero real external emails, and 11 accepted and one uncertain job preserved with zero replay after restore. Baseline scanning found no secret-shaped strings or prohibited paths in the reviewed source and history. The local checkpoint `cac5c8ea518a3d2d4b297979f48f29f958820c85` extends `156506c`. The original MIT license blob remains `a2fed7461b53a875e3120d7bda73dd6e76b9150f`.

## IPC authorization

The inventory accounts for 120 production commands. Its check reconciles the registered handler table, app manifest and permissions exactly. The Tauri generated context checks each allow and deny decision against the actual compiled capability. The main handler additionally requires its owning window and WebView label to match the workspace. This handles invalid window context independently of Tauri's WebView capability matching. Runtime and domain behavior carry their own coverage. Local main application code can still invoke the named application operations, so native preview isolation and confirmations remain material security controls. [IPC authorization matrix](PHASE_7_1_IPC.md)

The command surface exposes no generic SQL, shell, credential retrieval or unrestricted path invocation. Native pickers and expected revisions scope file and write operations. Queue launch and follow-up handling retain durable approval, suppression and freshness checks. Malformed and oversized input checks use isolated synthetic data. The QA profile, test clock, private CA and fixed picker controls remain feature-gated. Production-native results and the binary comparison are recorded below.

## Malformed-input matrix

| Input or boundary | Evidence and expected outcome | Remaining coverage |
| --- | --- | --- |
| CSV encodings and framing | Explicit malformed UTF-16, embedded NUL, unclosed and malformed quoting cases reject. Oversized header, row count and cell length exercise structural and row-level limits. Valid Unicode, delimiters, escaped quotes, incomplete rows and rollback have existing coverage. Duplicate email labels require explicit mapping. | Additional delimiter/encoding corpus fuzzing and desktop cancellation stress. |
| XLSX structures and formulas | Truncated workbook cases reject. Oversized worksheet rectangles and expanded XML parts hit bounds. Formula contacts are classified without importing computed values. CSV output neutralizes formula-like strings. | Whole-package mutation fuzzing across alternate spreadsheet producers. |
| MIME and inbound content | Header truncation and oversize mark coverage gaps. Duplicate identity headers mark malformed. Bounded deterministic random header corpus checks parse invariants. Invalid transfer input cannot opt out or produce a delivery-status action in the tested fixture. Existing HTML sanitization tests, bounded sections and TLS loopback tests cover incoming display. | Broad MIME nesting, unusual charset and transfer variants, and vendor-specific contradictory notifications need a larger corpus. |
| Reply identity and delivery actions | Existing sequence tests cover alternate senders, ambiguous and conflicting context, suppression and final delivery freshness. Invalid or ambiguous mail identity cannot be treated as verified unsubscribe evidence by the tested paths. | Systematic independent mutation of all reference and Message-ID combinations. |
| Templates and personalization | Existing tests bound output and variables, reject malformed rich nodes, unsafe link schemes and header control characters, and escape personalized HTML. Rust strings enforce valid Unicode at deserialization. | Large combinations of serialized invalid Unicode and rich document variants have focused rather than exhaustive coverage. |
| Attachments | Existing path, type, size, missing or changed hash checks reject invalid assets. New Windows junction regression checks a real benign junction and the same document at its ordinary location. | Concurrent reparse changes by a separate process with write access to the selected tree are outside this fixture. |
| Workspace archives | V1 directory preflight checks count, offsets and metadata bytes before opening the ZIP index. Existing header consistency, archive expansion, member paths, manifest, digest, schema-version and SQLite integrity tests remain in place. Rejection leaves the existing workspace available. | Full device failure during archive publication and interruption in the middle of a native restore remain gaps. Restore accepts Pigeon-generated commentless ZIP32 V1 archives. |
| Structured IPC and SQLite | Typed deserialization, SQL bindings and revisions protect malformed IDs, dates, monetary values and concurrent operations. Existing tests cover unsupported migration, stale revisions, queued submission recovery and reminder/calendar boundaries. | Per-field IPC fuzzing for all 120 commands remains open. |

## Accessibility

The audit applied WCAG 2.2 A and AA tagged axe-core 4.14.1 rules to 22 native WebView2 surfaces across two themes. No automated violations were reported. `DataDialog` assigns a distinct accessible title ID to each instance. Native and browser fixture checks verified the import dialog name, initial focus, keyboard movement, Escape cancellation and return to the launch button. The actual WebView2 accessibility tree reported **Import contacts**, **Close dialog**, and **Choose file** with focus on **Choose file**. The keyboard controls, tree and screenshots are separate from the automated axe rules. [WCAG 2.2](https://www.w3.org/TR/WCAG22/)

Windows Narrator is present. A verified speech session and a full live walkthrough of every privileged dialog are separate from automated checks. The review retains unresolved audit rules that require human judgment, OS dialog behavior, populated-data variations, and native DPI and contrast scenarios. It does not establish WCAG conformance.

## Clean installation and upgrade

No usable clean Windows environment was available. The workstation has WebView2 and development tools. Hyper-V inventory in the Windows user session showed zero guests and `WindowsSandbox.exe` was absent. Owner action is to supply an isolated Windows x64 guest or a separate clean Windows x64 test host without Pigeon and the development toolchain, with access to install the candidate and observe WebView2 bootstrap, offline startup, Credential Manager, file dialogs, restart and uninstall. No virtualization or security settings were changed.

The exact production NSIS installer upgraded `0.1.0-dev` to `0.1.1-dev` in a dedicated per-user installation directory on the development workstation. The installed executable bytes, shortcut target, original MIT license and third-party notices all matched. Uninstall removed the test installation and left the existing workspace database byte-for-byte unchanged.

The separate QA NSIS upgrade passed with the same versions and a dedicated test identity. The older installed app opened the verified synthetic Phase 7 snapshot and added a synthetic Windows vault entry. The updated shortcut pointed to the installed executable, which the harness launched directly. Contacts, list, templates, campaign revisions, jobs, suppressions, enrollments, lead, task and preferences matched across the transition. The attachment digest and vault reference survived, and the synthetic credential was then removed. The upgraded app retained 11 accepted and one uncertain job, while dispatch stayed suspended and the recorded attempt count remained 14. The QA setup was uninstalled. The schema remained at version 9 throughout, so no version-changing migration ran. Interrupted installation remains unverified. The newer installer rejects installing over a newer package when its own version comparison applies. Older installers apply their own policies, and forward-only schema evolution can prevent opening a newer profile with an older executable.

## Backup confidentiality and distribution

Archives remain plaintext. The native warning precedes the save dialog, archives exclude credential values and references, and Git ignores `.pigeonbackup`, SQLite and ordinary report export paths. Diagnostic exports use a separate redacted allowlist. The local restore procedure leaves scheduling suspended and requires account revalidation where the backup cleared endpoint state. Protected backup storage and restricted Windows access are pilot requirements. [Backup guidance](KNOWN_LIMITATIONS.md) · [Pilot runbook](PILOT_RUNBOOK.md)

The final QA executable restored the exact verified Phase 7 V1 archive through the Windows file picker into a fresh isolated profile. The restore preserved the attachment hash, 11 accepted jobs and one uncertain job, and kept dispatch suspended. The archive can contain contact data, private correspondence and managed attachments even though it excludes credentials.

The original MIT license is preserved. The locked Windows build and frontend have a CycloneDX inventory of 355 package coordinates. The installer is configured to ship the original license and collected third-party notices. Nine crates lacked standalone notice text in the local package roots reviewed by the collector. Exact source and notice disposition must be confirmed for public redistribution, including the MPL packages. Synthetic screenshots and responsible outreach limits remain documented. Review the private disclosure channel and verified source provenance before sharing a binary. [Third-party notices](../THIRD_PARTY_NOTICES.txt) · [MPL distribution FAQ](https://www.mozilla.org/en-US/MPL/2.0/FAQ/) · [Security policy](../SECURITY.md)

Another active product uses the name Pigeon for professional outreach. A separate Pigeon-branded desktop messaging product also distributes for Windows. These are obvious overlap findings from a limited public search. Owner review or a naming decision is required before public distribution. [Pigeon outreach announcement](https://www.linkedin.com/posts/usepigeon-dot-co_launch-update-were-pleased-to-announce-activity-7430981589116805120-VRXF) · [Pigeon desktop messaging downloads](https://pigeonmessage.io/docs/install-and-use-pigeon/)

The internal Windows installer is unsigned. SmartScreen or organization policy can warn or block execution. SHA-256 verifies agreement with a supplied checksum and carries no Authenticode publisher identity. Consider an explicitly labeled unsigned beta only after owner review of identity, integrity delivery, clean installation and signing policy. Keep Windows protections enabled. [Installation guide](INSTALLATION.md)

## CI and publication

The Windows job uses read-only contents permission, frozen frontend and locked Rust resolution, commit-pinned Actions, strict Rust linting, automated tests, unsigned NSIS packaging, and SHA-256 artifacts. The compiled registry matrix is tested locally. There is no privileged pull-request trigger or release credential. A branch push would publicly expose its Git history and source. This workflow's triggers are pull requests and manual dispatch, so a branch push alone does not schedule a run. Hosted CI needs separate authorization and an eligible PR or dispatch. The prepared branch and exact commit disclosure are recorded separately with the retained evidence.

## Regression and candidate verification

- Rust formatting and strict Clippy passed for the production and all-feature release builds. The two previous collapsible-branch warnings were corrected at the source. Intermediate compile and lint findings from the new authorization and test code were corrected and retained in the logs.
- **79 Rust tests**, **9 Vitest tests** and **11 Playwright tests** passed. Five opt-in Rust benchmarks remained ignored. TypeScript, ESLint and the locked production build passed. The keyboard-theme regression passed **8/8 isolated** and **16/16 concurrent** repetitions with no timeout increase.
- The exact production executable passed native IPC, oversized input rejection, startup, locking and restart checks. The smoke recorded 20 route captures and six viewport captures. The production image excludes the fixture flag, private test CA path, simulated clock and fixed picker markers that were present in the QA image. Sensitive-data and binary checks are captured in the evidence bundle.
- The separate final QA build passed the loopback SMTP and IMAP workflow. It recorded seven initial and four follow-up acceptances, reply, bounce and opt-out classification and a safe deferral on an inbox outage. The native run reported zero external submissions. Its credential scan found no secret canaries across 375 inspected synthetic files.
- The public npm registry and refreshed RustSec database produced zero known vulnerability results for the locked graphs. RustSec revision `b6bd079d7ce4e1ea314929f0f34728f9a4bef488` retains the informational lockfile-only `chrono` maintenance notice that was absent from the Windows component inventory.

| Artifact | SHA-256 |
| --- | --- |
| `test-results/phase-7.1/candidate/pigeon.exe` | `0c3814a4e275b2b15db62aa9f734477e388198c90a3a95c75a7cfc53dd9b16c0` |
| `test-results/phase-7.1/candidate/Pigeon_0.1.1-dev_x64-setup.exe` | `6a576758198fef55587e8931fad002fcc3f0664d684bae499db823710a3934a0` |
| Separate internal QA executable | `2c002d8cb605ca02937e80ab6fa4b89d50bdc173047d127463a756a534216921` |

## Acceptance gates

| # | Gate | Result |
| ---: | --- | --- |
| 1 | Production IPC inventory | Pass. All 120 handlers reconcile. |
| 2 | Per-command authorization | Pass for compiled Tauri authorization and application label guard. Representative production-native command checks complement the matrix. |
| 3 | QA exclusion | Pass. Separate builds and release-image marker checks. |
| 4 | Systematic input inventory | Pass. Structured corpus and coverage matrix. |
| 5 | Safe rejection coverage | Partial. Focused tests passed. Exhaustive field fuzzing, unusual MIME variants and interruption cases remain open. |
| 6 | Accessibility | Partial. Targeted defect fixed, automated audit and keyboard checks passed. Manual screen-reader speech and broader states remain open. |
| 7 | Strict Clippy | Pass in both supported release feature sets. |
| 8 | Frontend and backend regressions | Pass. 79 Rust, nine Vitest and 11 Playwright tests. |
| 9 | Keyboard-theme reliability | Pass. Isolated and parallel repeats stayed green. |
| 10 | Clean Windows installation | Blocked. No clean guest or separate endpoint available. |
| 11 | Version-changing upgrade | Pass on the development host for the exact production installers and the separate QA workspace preservation scenario. |
| 12 | Backup confidentiality | Pass for disclosure and legacy restore. Protected storage is required for pilot data. |
| 13 | Distribution review | Partial. Inventory and packaged notices prepared. Nine upstream notice dispositions, the naming conflict and distribution policy need owner review. |
| 14 | Artifact hashes | Pass. Separate executable, installer and QA hashes. |
| 15 | Production-native verification | Pass on the development workstation. |
| 16 | Hosted CI | Blocked on explicit authorization and a workflow-triggering PR or dispatch. |
| 17 | Critical and High findings | Pass within the tested pilot scope. No confirmed unresolved Critical or High findings. |
| 18 | Real external mail | Pass. Zero external submissions. |
| 19 | Retained evidence | Pass. The prior 331 retained artifacts were checked. The new immutable manifest records this phase's source and verification. |

## Owner actions and evidence

Supply a disposable clean Windows x64 environment for installer validation. Approve and scope any internal provider verification separately. Resolve the public product-name overlap and review unsigned distribution, upstream notices and disclosure ownership. Approve source publication and the hosted verification mechanism only after reviewing the exact branch, commit and file inventory in `push-review.txt`. A SHA-256 match or a passing local run does not grant publication approval.

The retained run is `acceptance-evidence/phase-7.1/cac5c8e-windows-acceptance`. It contains the prior-evidence verification, checksums, authorization inventory, audits, source fingerprint, upgrade and restore evidence, native screenshots and loopback recording. Raw archives and workspace files stay outside the evidence bundle.
