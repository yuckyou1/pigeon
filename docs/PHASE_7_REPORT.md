# Pigeon Phase 7 acceptance report

10 December 2026 · Windows x64 · `0.1.0-dev` unsigned candidate

| Decision | Result | Basis and release conditions |
| --- | --- | --- |
| Controlled pilot | **CONDITIONAL GO** | The Windows candidate and separate loopback lifecycle tests support a narrow supervised pilot. First obtain owner approval, validate the actual mailbox with internal recipients, use a protected device and backups, and confirm provider and recipient-policy eligibility. Start with follow-ups disabled. These are admission conditions, and no real provider was contacted in Phase 7. |
| Public GitHub beta | **NO-GO** | Clean-host installation, prerequisite and version-changing upgrade are unverified. Hosted CI has not run, strict Clippy has two failures, and signing and distribution policy, private disclosure and third-party notices require owner review. |
| Stable production release | **NO-GO** | Requires clean-host and signed release coverage, a successful authorized pilot, provider verification, operational support and closure or acceptance of remaining accessibility, performance and data confidentiality gaps. |

Phase 7 provides a release candidate and scoped safety evidence. It leaves open gates where the environment or verification did not support the full claim. The [release checklist](RELEASE_CHECKLIST.md), [limitations](KNOWN_LIMITATIONS.md) and [pilot runbook](PILOT_RUNBOOK.md) capture those operating boundaries.

## Phase 6 checkpoint and regression baseline

Verified 148 source fingerprints and 51 Phase 6 artifacts, plus 166 artifacts from Phases 3–5. The Phase 6 build checksum was `44ee932869d7417b9a2dcc227fc75cbc1a8a778d7cc55e3936fb73bef126f3f0`. Prior evidence preserved 11 accepted submissions, one uncertain submission, dispatch suspension and zero replay after restore. Re-ran the baseline with 74 Rust, nine Vitest and ten Playwright tests passing. The separate timing stress run reproduced instability. A local secret-oriented scan and Git history scan returned zero matches. Checkpoint `156506c9fcb8853a925e4ed6a7c23aa1abf7c5c5` extends `20cfcf0` and preserves the original MIT license and Git ancestry.

## Security and reliability

Ordinary Windows builds now exclude controlled workspace, simulated-clock, test CA and fixed picker inputs. The release smoke executed real IPC, rejected a malformed theme value and ungranted plugin commands, and verified that an untrusted origin did not replace the local page or open a child WebView. An explicit navigation initiated from the trusted renderer reached the loopback TCP listener before the denied outcome. Keep the navigation hook and content sandbox boundaries distinct. The loopback workflow checked that inert incoming email content made no external renderer requests. Exhaustive untrusted-origin and command authorization fuzzing remain unverified.

The credential read buffer is wiped before release. Windows Credential Manager round-trip, deletion and fallback paths passed on the host, and native mail used verified TLS on controlled SMTP and IMAP. Exact credential canaries were absent from 868 inspected files in the final synthetic workflow, including its SQLite, WAL, synthetic profiles and retained artifacts. Crash dumps and all OS-managed memory remain outside the scan. Native backup warned before selecting a plaintext destination. ZIP consistency checks were added and corrupt or incompatible archive cases preserved the existing workspace. Encryption was evaluated and deferred pending a reviewed streaming format and independent validation.

The queue test terminated actual child processes with a claimed job, after final authorization, and after persisting acceptance. Restart suspended dispatch and recovered the respective states as queued, uncertain and accepted. Uncertain and accepted jobs could not be reclaimed. Other tests cover database-write failure after acceptance, duplicate launch, competing claims, late suppression, shared caps, time windows and DST. Deterministic OS sleep/wake and each DNS, resource and database fault permutation were not separately tested. [Audit and limits](SECURITY_AUDIT.md) · [Findings and severity](SECURITY_FINDINGS.md)

## Windows packaging

- Production executable SHA-256 `6c78b56d2e1d29c0abffbf071a0c44fc9bcbeacfe6f4a9cb2f71442e36e979ec`
- NSIS candidate SHA-256 `5e7d233bcd835b049044089379fdf433b965a9a22341e0d940bb46e3e3cb36e4`
- Controlled QA executable SHA-256 `955e34d4c240f7a1c94f04da2e1832c03e3fce1058c14a4600d810230e0a4626`

The ordinary executable, installer and checksum file are staged under `test-results/phase-7/candidate`. The installer and executable are unsigned. The installer ran per-user on the existing Windows host with WebView2 present. It registered its name, version, icon and Start Menu shortcut, installed bytes identical to the production executable, reinstalled at the same version and uninstalled while retaining the workspace. A clean VM could not be verified. Clean-host WebView2 installation, full upgrade and optional deletion of workspace data remain open. [Installation guide](INSTALLATION.md)

## Native business workflow

The ordinary executable passed its Windows WebView2 smoke on rerun. The loopback SMTP, IMAP and recovery workflow used the separately compiled QA binary, which enables isolated profile and CA selection. The harness configured the controlled sender and seeded some draft inputs through the same typed native commands the UI calls. Production screens performed template personalization, prepare and launch confirmations, live monitoring, reply handling, emergency stop, CRM, reporting, backup and restoration. A dedicated native Windows CSV picker run completed the import check. XLSX and PDF selection used QA fixture paths. No real mail endpoints or recipient data were used.

| Steps | Verified workflow |
| --- | --- |
| 1–6 | Fresh native workspace, sender configuration, real OS credential lifecycle, XLSX import and separate native CSV import, address deduplication and suppression. The three-row CSV committed one address and excluded one case duplicate and one suppressed address. |
| 7–13 | Template version, Unicode personalization, managed PDF, three-step sequence, prepared revision, recipient preview and explicit launch. |
| 14–22 | One recipient per SMTP submission, real loopback human, out-of-office, bounce and opt-out handling, reply termination, eligible follow-ups, outage deferral, and an uncertain submission without a final SMTP reply. |
| 23–29 | Manual close without resending, linked lead, stage transition, task, meeting, cohort analytics, CSV and XLSX. The fixture recorded seven accepted initial messages, four accepted follow-ups, one unique human responder and one converted recipient among seven contacted addresses. |
| 30–35 | Consent before backup, native file selection and restore into an empty synthetic workspace, verified attachment, suspension, Windows process restart and emergency stop. The restored workspace had 11 accepted and one uncertain job before reconciliation. No job replayed. |

The first Phase 7 workflow timed out at the native CSV picker. The retry completed the lifecycle using XLSX and the CSV-specific rerun completed native CSV and deduplication separately. The 778-frame fixture workflow recording shows the app surface. Separate screenshots show the Windows plaintext backup warning and restore confirmation.

## Automated checks and dependency inventory

- Rust host rerun passed **75** with **5** opt-in benchmarks skipped. All four Phase 7 operations workload sizes were run explicitly and passed. The first sandboxed run stopped when Credential Manager access was unavailable. An intermediate host invocation encountered a Windows executable file lock during a concurrent build. Both outcomes remain in the logs.
- Vitest passed **9**, TypeScript and Vite build passed, ESLint passed and Rust formatting passed. Strict Clippy found two pre-existing collapsible branches in CRM and reports. Those local warnings remain CI blockers.
- Playwright passed **10 of 10** on the built frontend. The isolated keyboard run passed **8 of 8**, and concurrent stress passed **16 of 16** with four workers. An earlier single-worker repetition passed seven of eight, with the failure at page navigation before keyboard input. Earlier dev-server and command-lock attempts are retained. The browser fixtures remain separate from native acceptance. [Accessibility report](ACCESSIBILITY_REPORT.md)
- RustSec `b6bd079d7ce4e1ea314929f0f34728f9a4bef488` and npm advisory scans returned zero known vulnerabilities. RustSec reported one lockfile-only maintenance notice for `chrono`, absent in the Windows graph. The Windows CycloneDX inventory covers 355 package coordinates including Rust build dependencies and frontend production dependencies, with declared license metadata for all. The inventory and review do not certify all redistribution obligations or installer prerequisites. [Security audit](SECURITY_AUDIT.md)
- Measured p95 at 50,000 records was 268.2 ms lead page, 3,336.8 ms common campaign analytics, 210.8 ms Overview, 1.3 ms Inbox and 25.7 ms campaign monitor. Three targets were met. [Performance report](PERFORMANCE_REPORT.md)

## Acceptance gates

Twenty-seven gates passed at the stated scope. IPC authorization coverage, malformed input coverage and accessibility remain partial.

| # | Gate | Status and evidence |
| ---: | --- | --- |
| 1 | Source-level security audit | Pass. [Security audit](SECURITY_AUDIT.md) |
| 2 | Disposition confirmed findings | Pass. [Findings register](SECURITY_FINDINGS.md) |
| 3 | Unresolved Critical or High in pilot scope | Pass. Confirmed High fixture boundary corrected in the ordinary binary. |
| 4 | Credential storage and redaction | Pass in synthetic scope. Native Credential Manager and exact canary scan. |
| 5 | IPC authorization | Partial. Local commands, invalid payload and denied capabilities tested. Untrusted navigation stayed out of the main page and created no child. Comprehensive remote invocation coverage is open. |
| 6 | Malformed input and content handling | Partial. Import, file, MIME, template, formula and archive regressions passed. Full cross-parser fuzzing and adversarial Windows reparse testing remain open. |
| 7 | TLS security | Pass in loopback scope. Trust and protocol tests. Live provider trust remains a Phase 8 task. |
| 8 | SMTP failure recovery | Pass in tested scope. Uncertainty, process termination and persistence failure regression. Individual fault and OS sleep permutations remain open. |
| 9 | IMAP synchronization recovery | Pass in tested scope. UIDVALIDITY, duplicate, coverage and outage checks. |
| 10 | Conservative ambiguous replies | Pass in tested scope. Alternate-address, unrelated and ambiguous reply fixture plus unit correlation coverage. |
| 11 | Suppression | Pass in tested scope. Registry, import, permanent bounce, opt-out, final authorization and restore tests. |
| 12 | Follow-up inbox freshness | Pass. Native outage hold and final boundary regressions. |
| 13 | Emergency stop persistence | Pass. Native restart and explicit safety controls. |
| 14 | Backup and restore safety | Pass for V1 synthetic restore. Verified archive, rejected malformed input, attachment and durable states. |
| 15 | Backup privacy limitation | Pass. Explicit native consent, plaintext warning and documented controls. |
| 16 | Performance bottlenecks | Pass for measurement and targeted optimization. Two targets missed. |
| 17 | Independent analytics correctness | Pass. Database assertions and native cohort denominators. |
| 18 | Keyboard stability investigation | Pass for diagnosis and fix. Native, isolated and concurrent repetitions reported separately from startup failures. |
| 19 | Native usability routes | Pass for route, viewport and theme smoke. Ten routes in both themes on the ordinary executable. |
| 20 | Accessibility | Partial. Keyboard and labeling checks exercised. Screen reader, exhaustive contrast and actual scaling coverage are open. |
| 21 | Windows package | Pass. Verified NSIS generation and checksums. |
| 22 | Installation and removal | Pass on the existing host. Clean-host and version-changing upgrade unverified. |
| 23 | Unsigned status | Pass. Authenticode and documentation. |
| 24 | Provider compatibility | Pass for documentation. Official sources and no live compatibility claims. |
| 25 | Open-source documentation | Pass. Repository and operator documentation prepared. |
| 26 | Dependency and licensing audit | Pass for advisory revision, graph and declared license review. Release notice compliance remains a distribution task. |
| 27 | Full native acceptance | Pass on the split builds. All 35 scenarios exercised across the QA workflow and native CSV check. The ordinary executable was verified for install, IPC, routes and restart, with controlled transports absent by design. |
| 28 | Previous regressions | Pass for the Rust, Vitest and compiled-frontend Playwright suites. Browser startup failures and the independent strict Clippy failure remain recorded. |
| 29 | Prior acceptance evidence | Pass. All 217 retained artifacts verified. |
| 30 | Zero external email | Pass. Loopback protocol counters, fixture address restrictions and no active account in the ordinary smoke profile. |

## Evidence

The Phase 7 manifest is under `acceptance-evidence/phase-7/156506c-windows-acceptance`. It records the worktree source fingerprint, separate binary hashes, benchmark logs, test and installation outputs, synthetic screenshots, and both native WebView recordings. The evidence bundle excludes raw workspaces, credentials, raw backup/export files, private keys and browser profile directories.
