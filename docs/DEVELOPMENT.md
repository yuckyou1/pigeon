# Development setup

Pigeon targets Windows x64 first. Use the Microsoft C++ Build Tools Desktop development with C++ workload, MSVC x64/x86, a Windows SDK, and Evergreen WebView2. Use Rust `1.100.1` on `x86_64-pc-windows-msvc`, Node 22.14 or a newer supported Node 22 patch, and pnpm `10.5.0`. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) and the [Rust MSVC toolchain guide](https://rust-lang.github.io/rustup/installation/windows-msvc.html).

Verify the environment and build:

```powershell
rustc -Vv
cargo --version
node --version
pnpm --version
pnpm install --frozen-lockfile --strict-peer-dependencies
pnpm tauri info
pnpm tauri dev
```

The development server binds to `127.0.0.1:1420`. Shut down any stale owned development instance before starting another. The production executable embeds the UI and launches offline, while dependency installation requires network access. If MSVC linking fails with `link.exe` or an SDK library missing, check the C++ workload and installed Windows SDK in Visual Studio Installer. Retry from an x64 Native Tools shell if compiler discovery fails.

If using this checkout's project-local Rust installation, configure only the current shell before building:

```powershell
$env:CARGO_HOME = Join-Path (Get-Location) '.tooling/cargo'
$env:RUSTUP_HOME = Join-Path (Get-Location) '.tooling/rustup'
$env:PATH = (Join-Path $env:CARGO_HOME 'bin') + ';' + $env:PATH
```

## Verification

```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm exec playwright install chromium
pnpm test:browser
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --all --check
cargo clippy --manifest-path src-tauri/Cargo.toml --release --locked --all-targets --features custom-protocol -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol
pnpm tauri build --no-bundle
```

The two lockfiles define the resolved graphs. Windows CI validates them in a hosted checkout. Browser tests inject a synthetic IPC adapter at runtime. The native smoke uses the production executable, the installed WebView2, real IPC, two native processes, and SQLite.

Use a disposable Windows test user or a fresh workspace for the native smoke. The smoke exercises real preferences in the app profile and restores the original theme on success. It starts a process-only loopback WebView2 debugging port, blocks external browser networking with a test proxy, and writes sanitized evidence under `test-results/phase-1-native`. An FFmpeg executable with MJPEG decoding and VP9 encoding enables a WebView2 recording. Provide its local path through `PIGEON_FFMPEG`.

```powershell
node scripts/native-smoke.mjs
& .\src-tauri\target\release\pigeon.exe
```

Stop an existing Pigeon session before running the smoke. Test route artifacts exercise WebView2 rendering at documented viewport sizes. Change the display scale on a dedicated test machine to test the full native title bar and screen DPI transitions.

## Phase 2 native workflow

The mail integration test starts synthetic loopback services through Node and uses OpenSSL from Git for Windows to generate ephemeral certificates. Set `PIGEON_TEST_OPENSSL` to another local OpenSSL executable if needed. The tests leave Windows trust unchanged.

Build and copy the optional QA executable before rebuilding the production executable. The QA profile and test trust hooks are excluded from the production build.

~~~powershell
pnpm tauri build --no-bundle --features qa-fixtures
Copy-Item -LiteralPath src-tauri/target/release/pigeon.exe -Destination .tooling/pigeon-phase2-qa.exe
node scripts/phase2-native.mjs
pnpm tauri build --no-bundle
node scripts/native-smoke.mjs src-tauri/target/release/pigeon.exe test-results/phase-2-production
~~~

Provide a local VP9-capable FFmpeg executable through `PIGEON_FFMPEG` to encode the recording. The QA script uses synthetic addresses and credentials in a temporary workspace and removes its test account after restart verification. Evidence files stay in the ignored `test-results/` directory. [Phase 2 execution report](PHASE_2_REPORT.md)

## Phase 3 verification commands

Run the production picker and composition workflow in a disposable Windows workspace or one that contains only the Phase 2 synthetic records. Select the workbook and PDF paths that the script prints. Use `PIGEON_FFMPEG` to capture the WebView2 recording.

~~~powershell
pnpm tauri build --no-bundle
node --disable-warning=ExperimentalWarning scripts/phase3-native.mjs
$env:PIGEON_BENCH_COUNT = '50000'
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol --test studio -- --ignored --exact benchmark_preparation --nocapture
~~~

Run the backend benchmark with 100, 1,000, 10,000 or 50,000. For renderer frame measurements use `scripts/studio-renderer-benchmark.mjs` with a QA executable copied to `.tooling/pigeon-phase3-qa.exe`. It seeds a disposable temporary workspace and exercises the same native preparation commands. Build and preserve the production executable separately. [Phase 3 execution report](PHASE_3_REPORT.md)

## Phase 4 verification commands

The original Phase 4 acceptance used the then-production executable. From Phase 7, rebuild these controlled tests with `qa-fixtures`. The fixture uses only loopback and a temporary CA. Set `PIGEON_FFMPEG` to capture the native screen recording.

~~~powershell
pnpm tauri build --no-bundle --features qa-fixtures
node --disable-warning=ExperimentalWarning scripts/phase4-native.mjs
node --disable-warning=ExperimentalWarning scripts/phase4-renderer-benchmark.mjs
$env:PIGEON_QUEUE_BENCH_COUNT = '50000'
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol --test delivery -- --ignored --exact benchmark_delivery_queue --nocapture
~~~

Stage the native and benchmark evidence outside Playwright's own output via `node scripts/retain-evidence.mjs <run-config.json>`. Check an archived run with `node scripts/retain-evidence.mjs --verify phase-4/<run-id>`. [Phase 4 execution report](PHASE_4_REPORT.md)

## Phase 5 verification commands

Use the `qa-fixtures` executable for the native inbox and sequence workflow. The SMTP and IMAP fixtures bind to loopback and share a disposable test CA. Set `PIGEON_FFMPEG` for the WebView2 recording.

~~~powershell
pnpm tauri build --no-bundle
node --disable-warning=ExperimentalWarning scripts/phase5-native.mjs
node --disable-warning=ExperimentalWarning scripts/phase5-renderer-benchmark.mjs
$env:PIGEON_SEQUENCE_BENCH_COUNT = '50000'
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol --test sequences -- --ignored --exact benchmark_sequence_lifecycle --nocapture
~~~

The backend benchmark accepts 100, 1,000, 10,000 and 50,000 enrollments. Preserve verified results with `scripts/retain-evidence.mjs`. [Phase 5 report](PHASE_5_REPORT.md)

## Phase 6 verification commands

Use a `qa-fixtures` build for the historical Phase 6 workflow under Phase 7 and later sources. The workflow extends the loopback Phase 5 fixture and includes native Windows file dialogs for ICS, CSV, XLSX, and workspace backups. The console prints the path expected by each dialog. Restore only into the empty synthetic workspace that the verification script creates. Set `PIGEON_FFMPEG` to an ffmpeg executable with VP9 support to record the WebView2 workflow.

~~~powershell
pnpm build
cargo build --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol,qa-fixtures
node scripts/phase5-native.mjs src-tauri/target/release/pigeon.exe test-results/phase-6-native --phase6
node scripts/phase6-renderer-benchmark.mjs src-tauri/target/release/pigeon.exe
$env:PIGEON_OPS_BENCH_COUNT = '50000'
cargo test --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol --test operations -- --ignored --exact benchmark_operations --nocapture
~~~

The backend and renderer workload sizes are 100, 1,000, 10,000 and 50,000. Preserve the measurements, executable SHA-256, and verified synthetic evidence without including workspace databases, backup contents or credentials. [Phase 6 report](PHASE_6_REPORT.md)

## Phase 7 candidate and synthetic acceptance

```powershell
node node_modules/@tauri-apps/cli/tauri.js build --bundles nsis --ci --no-sign --no-binary-patching -- --locked
node scripts/native-smoke.mjs src-tauri/target/release/pigeon.exe test-results/phase-7/production-smoke
cargo build --manifest-path src-tauri/Cargo.toml --release --locked --features custom-protocol,qa-fixtures
Copy-Item -LiteralPath src-tauri/target/release/pigeon.exe -Destination .tooling/pigeon-fixtures.exe
node scripts/phase5-native.mjs .tooling/pigeon-fixtures.exe test-results/phase-7/native --phase7
node scripts/phase7-native-import.mjs .tooling/pigeon-fixtures.exe test-results/phase-7/native-csv
```

Preserve the ordinary executable before compiling the fixture, since Cargo reuses its output path. Run installed smoke in a disposable Windows user profile. For built-frontend Playwright checks, run `pnpm build`, set `PIGEON_BROWSER_USE_DIST=1` and run `pnpm test:browser`. Specify a free `PIGEON_BROWSER_TEST_PORT` when running independent checks on the same host. [Phase 7 report](PHASE_7_REPORT.md)

## Storage and recovery

The application data directory is resolved by Tauri. On a standard Windows profile it is `%APPDATA%\io.github.yuckyou1.pigeon`. The app creates `workspace.sqlite3`, its SQLite sidecars as needed, and a profile lock file. The window-state plugin owns a small local state file for window dimensions and maximize state. Leave these files out of Git.

When Pigeon reports a storage error, close competing application instances and check disk space and directory permissions. For future, unexpected, or damaged schemas, keep a copy of the original database and any sidecars before attempting recovery. Startup never resets a damaged workspace. A second process displays a blocked workspace while the first owns the profile.
