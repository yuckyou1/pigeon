# Phase 7 performance report

The Windows x64 workstation has a Core i5-12500H with 16 logical processors, 16 GiB RAM, Windows kernel build 26300 and WebView2 158.0.4370.61. The Rust backend benchmark uses release optimization, a fresh SQLite profile for each workload and equal numbers of synthetic leads, delivery jobs, conversations and inbox messages. Timings include selected backend query and result construction. They exclude HTML painting, interaction delays and SMTP/IMAP wait time.

## Workload measurements

Milliseconds rounded to the nearest millisecond. These are single samples comparable to Phase 6. The Phase 6 values come from its verified backend evidence, so differences include host load and storage timing. No persistent analytics cache was introduced.

| Workload | Lead page | Campaign analytics | Overview | CSV | XLSX | Backup | Restore |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Phase 7 · 100 | 3 | 11 | 2 | 2 | 6 | 102 | 191 |
| Phase 7 · 1,000 | 7 | 35 | 2 | 5 | 25 | 139 | 266 |
| Phase 7 · 10,000 | 55 | 475 | 37 | 46 | 252 | 731 | 1,157 |
| Phase 7 · 50,000 | 278 | 2,612 | 157 | 217 | 1,173 | 3,657 | 4,581 |
| Phase 6 · 50,000 | 304 | 3,651 | 156 | 245 | 952 | 2,991 | 4,255 |

Phase 7 peak test-process working set at 50,000 was 29.8 MiB and the generated SQLite image was 95.0 MiB. Phase 6 recorded about 41.3 MiB peak working set. This excludes the WebView2 processes. Restore and XLSX export were slower on this run. Backup validation adds header consistency checks to restore. These timings cannot isolate that change from concurrent host activity or filesystem variance.

## p95 targets at 50,000

Twenty samples per operation, using nearest-rank p95. The common analytics sample scopes to a single campaign. The campaign monitor and Inbox use first-page retrieval. The baseline did not capture comparable p95 values.

| Operation | p95 | Target | Result |
| --- | ---: | ---: | --- |
| Lead pagination | 268.2 ms | <100 ms | Above target |
| Common campaign analytics | 3,336.8 ms | <750 ms | Above target |
| Overview | 210.8 ms | <500 ms | Met |
| Inbox first page | 1.3 ms | <100 ms | Met |
| Campaign monitor first page | 25.7 ms | <100 ms | Met |

## Query changes and correctness

The lead list materializes the requested IDs in update order before expanding per-row links, values and campaign display data. SQLite uses `lead_updated` for the ordered first page and `lead_stage_updated` for an indexed stage lookup and stage counts. Filtering and alternate sorts can still traverse more rows. Campaign analytics lets SQLite plan filtered scans across acceptance and response CTE references while retaining recipient cohort deduplication. Accepted and inbox event lookups can use `operations_accepted` and `operations_inbox_events` range scans. These are isolated lookup plans. The whole campaign query still performs several recipient, reply and opportunity aggregations over a large cohort. That cost remains visible on the 50,000-record fixture.

The integration suite independently checks accepted recipients, reply and conversion denominators, deduplication across campaigns, multiple messages and values, currencies, reporting filters, date boundaries and zero denominators. The native controlled workflow verified seven unique recipients, seven accepted initial messages, four accepted follow-ups, one responder and one converted recipient. The measured code has no changes to delivery, freshness or snapshot transactions for performance.

## Resource coverage

Exact-package smoke recorded a first WebView page at 1.61 s in the initial run. The completed rerun recorded 2.45 s for the first launch, 2.27 s for the competing process in workspace recovery and 3.38 s when the workspace reopened. These samples measure spawn to WebView page availability without OS cache eviction or system idle measurement. Backend backup, large reports, restore and peak test-process memory were measured. A comparable cold vs warm sample series, OS-level steady CPU and memory for the app plus WebView2, loaded campaign memory, end-to-end large contact-import and mailbox-sync timings, and a shutdown distribution remain unverified. Initial native smoke timed out waiting for one process exit under concurrent work. The exact-binary rerun observed successful close and preference recovery.
