# Pigeon public beta launch drafts

Publish only after the scheduled release has passed its verification and approval gates. Confirm the name, download link, and version before using these drafts.

## GitHub release

Pigeon `v0.2.0-beta.1` brings professional email composition to a local-first Windows workspace. Start with an editable template, create a sender signature, preview each personalized email, and review the campaign before dispatch. Pigeon checks IMAP for replies and can stop eligible follow-ups when a reply is confirmed.

The beta targets Windows x64 and uses your existing compatible SMTP and IMAP mailbox. The installer is unsigned. Read the installation instructions, compare the SHA-256 checksums, and start with a mailbox and recipient list you control. [Installation](INSTALLATION.md) · [Provider compatibility](PROVIDER_COMPATIBILITY.md) · [Known limitations](KNOWN_LIMITATIONS.md)

## LinkedIn

Pigeon is a local-first Windows workspace for people who send individual outreach emails and want to review every campaign before it goes out. The beta adds a rich composer, reusable signatures and branding, and previews with real personalization values. Bring a compatible mailbox and try a small controlled run first. The project is open source under MIT. [Project and beta downloads](https://github.com/yuckyou1/pigeon)

## Product Hunt

Pigeon brings contacts, professional email composition, campaign review, reply handling, and leads into a Windows desktop app. Build a signature around your company details, personalize each message, and use a compatible mailbox you already control. The workspace stays in a local database. The open-source beta is for operators who want to supervise their email outreach.

## Open-source community

We’re looking for feedback on Pigeon, an MIT-licensed Windows outreach workspace built with Tauri, Rust, SQLite and React. The beta includes versioned templates, a durable SMTP queue, and IMAP-driven follow-up cancellation. Good first reports include Windows installation results, keyboard usability, and specific differences between previewed and received email. Please use synthetic data in public issues. [Repository](https://github.com/yuckyou1/pigeon) · [Contributing](../CONTRIBUTING.md)

## Short description

Local-first, open-source Windows email outreach with a professional composer, sender signatures, and reply-aware follow-ups.

## Long description

Pigeon gives freelancers and small teams a Windows workspace for individual, personalized outreach. Import contacts, compose rich or plain-text emails, reuse signatures and attachments, and verify the audience before approving dispatch. Pigeon connects directly to the configured SMTP and IMAP servers. The app records submissions and uses confirmed replies and opt-outs to stop eligible follow-ups. Local SQLite stores the workspace, and Windows Credential Manager stores passwords. A compatible mailbox and a supervised sending workflow are required.
