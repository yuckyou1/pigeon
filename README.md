# Pigeon

![Pigeon logo](src-tauri/icons/128x128.png)

Pigeon is an independent, open-source Windows desktop workspace for personalized email outreach. Bring your own mailbox, import contacts from CSV or XLSX, and prepare individual messages with reusable templates, signatures, and attachments. Review the audience before launching. Pigeon records SMTP submissions and uses IMAP replies and opt-outs to control follow-ups. Leads tracks opportunities, tasks, and meetings.

![Pigeon composer with a synthetic workshop proposal and a personalized preview](docs/assets/pigeon-composer.png)

![Pigeon starter template library in dark mode](docs/assets/pigeon-starter-library.png)

## Run on Windows

Pigeon targets Windows x64 and uses Microsoft Edge WebView2. Start with the first campaign guide on Overview, or reopen it later from Settings. Public installer distribution is pending. Published builds and their checksums will appear under Releases. [GitHub Releases](https://github.com/yuckyou1/pigeon/releases) · [Installation and upgrades](docs/INSTALLATION.md)

1. Add your mailbox and run both connection tests. The tests send no messages.
2. Import contacts and choose a starter template or write your own. Set up a signature or reusable company profile in Settings if needed.
3. Preview personalized HTML and plain text, review the recipients and attachments, and freeze the campaign before approving delivery.
4. Use Inbox and Activity to review replies, follow-up decisions, and submission results. [User guide](docs/USER_GUIDE.md) · [Composer and Signature Studio](docs/COMPOSER_AND_SIGNATURE_STUDIO.md)

## Email and privacy

Pigeon keeps the workspace in per-user SQLite and stores endpoint passwords in Windows Credential Manager. It connects directly to your configured SMTP and IMAP servers over validated TLS. Core use works without a Pigeon account or hosted backend. The internal pilot verified an eligible personal Gmail account using an app password. Check the provider matrix for configurable options and OAuth limitations. [Provider compatibility](docs/PROVIDER_COMPATIBILITY.md)

Scheduled dispatch requires a running app and a connection. Startup and restore leave dispatch suspended until an operator resumes it. SMTP acceptance can differ from inbox delivery. Follow-ups require a fresh inbox sync, and an uncertain submission needs manual review. Sending limits, consent and opt-out rules apply. Pigeon includes workspace-wide suppression and reply-based opt-out handling and does not include an HTTPS one-click unsubscribe service. [Known limitations](docs/KNOWN_LIMITATIONS.md)

Local workspace files, cached inbox records, exports, and plaintext backups can contain sensitive data. Use a private encrypted storage destination. Backups exclude account credentials. [Security audit](docs/SECURITY_AUDIT.md)

## Develop on Windows

Install the pinned toolchain and use synthetic records. [Development setup](docs/DEVELOPMENT.md) · [Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md)

```powershell
pnpm install --frozen-lockfile --strict-peer-dependencies
pnpm tauri dev
```

Build an unsigned desktop candidate locally with PowerShell 7.

```powershell
./scripts/windows-release.ps1
```

## Contribute

Pigeon is distributed under the MIT License. [License](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md) · [Contributing](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Vulnerability reporting](SECURITY.md) · [Changelog](CHANGELOG.md)
