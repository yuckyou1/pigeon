# Phase 7 desktop usability and accessibility

Reviewed Overview, Contacts, Campaigns, Sequences, Inbox, Templates, Leads, Email Accounts, Activity and Settings on the Windows WebView2 production executable. The smoke captured all ten routes in both themes. It exercised viewport widths from 853 through 2560, including 1280 × 720, 1366 × 768, 1920 × 1080 and 2560 × 1440. The host reported a native scale of 1.25. The 1.0, 1.25 and 1.5 viewport sweeps use CDP emulation and do not verify Windows title bars, modal DPI transitions or multiple displays.

| Review area | Evidence and disposition |
| --- | --- |
| Navigation and focus | Browser keyboard test exercises skip-to-content, heading focus, the Settings navigation link and sidebar collapse. Windows smoke checks link names, route headings, current-route state and native radio selection. |
| Theme | Replaced the Radix roving-focus group with labeled native radio inputs. Preserved the System, Light and Dark choices and selected styling. `:focus-visible` retains explicit focus treatment. Theme changes persist in SQLite. |
| Timing failure | Radix deferred arrow-driven focus with a timer. The radio selected the new value only while the arrow key flag remained set, so `keyup` could clear the flag before focus moved. Phase 6 captured a focused Light radio with `checked=false`. Phase 7 changes the control rather than increasing the test timeout. Separate browser timeouts in navigation under load occurred before theme selection. |
| Overflow and table scrolling | Asserted document and main-region horizontal bounds. Dense in-panel tables intentionally scroll within their regions. Native report dialogs and the synthetic CRM workflow exercised focused forms, row links and stage selection. |
| Forms, status and destructive actions | Synthetic steps check label-based controls and named dialogs. Workspace and dispatch state, errors and suppression use text alongside colors. Manual inspection checked the native plaintext-backup and restore dialogs. |
| Base palette contrast | Against the default surface, the light theme's text, muted text and focus accent measure 14.76:1, 6.96:1 and 7.79:1. The dark theme measures 13.69:1, 8.53:1 and 8.72:1. These are sampled CSS token pairs. |
| Keyboard alternatives | Leads expose a labeled stage selector on the detail and board interfaces. Standard form inputs, sidebar links and native file dialogs are operable without drag-and-drop. |
| Remaining review | Full assistive technology pass with Windows Narrator or NVDA, WCAG contrast coverage of all interaction states, complete modal focus cycle and restoration, high contrast, actual system theme-change events and native multi-DPI tests remain open. Source and viewport checks do not establish WCAG conformance. |

The dedicated browser suite exercises the ten routes in Chromium with a fixture IPC adapter. The Windows smoke uses the exact candidate binary. The native workflow uses the QA release-profile binary and isolated SMTP/IMAP transports. The [Phase 7 report](PHASE_7_REPORT.md) retains failed attempts and rerun counts alongside passed checks.

## Phase 8A Windows Narrator

Windows Narrator Speech Recap confirmed announcements on a populated synthetic `0.1.1-dev` native QA build using the shared frontend. The recap showed the Pigeon document and Skip to content link, Contacts and Add email account dialogs with named close buttons, focus returned to their invoking controls, Campaigns and Inbox headings, the expanded Dispatch suspended control, Activity and Settings headings, and the backup restore Open dialog with focus on File name. The native picker was cancelled before selecting an archive. A synthetic uncertain record opened in the delivery view. Attempting Review launch announced the missing-password guard.

This is a representative screen-reader check. The full confirmation dialog, enabled emergency stop, detailed inbox and uncertainty actions, native DPI and contrast variations and an end-to-end spoken restore confirmation require separate verification. [Microsoft Narrator Speech Recap](https://support.microsoft.com/en-us/accessibility/windows/narrator/complete-guide-to-narrator)
