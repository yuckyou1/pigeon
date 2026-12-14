# 0004 · Inbox correlation and provider identity

**Status** Proposed · 2026-12-10

**Context** Email subjects and sender addresses are ambiguous. Follow-ups require the latest safely processed view of replies, bounces and opt-outs. OAuth verification and tenant consent can affect public distribution.

**Decision** Start with SMTP/IMAP and incremental checkpoints. Require scoped IDs and header evidence for automatic association. Refresh inbox in a bounded interval before each follow-up and defer on sync failure. Pause on ambiguous associations. Gate public Gmail API integration on scope and verification review. Use public native authorization code flows with PKCE. Evaluate delegated Microsoft Graph later.

**Alternatives** Address/subject matching alone risks wrong associations. An embedded login webview weakens the native OAuth browser boundary. Mandating a centralized connector adds private mail processing and operational dependencies.

**Consequences and revisit** Some replies require manual review, and a provider snapshot cannot eliminate races with mail still in transit. Revisit when documented provider APIs improve checkpoints, classification or authorization scope choices. [Provider gates](../EMAIL_ENGINE.md#oauth-integration-and-distribution-gates)
