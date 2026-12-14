# Internal mailbox acceptance

Use a separately approved dedicated mailbox and three to five owner-controlled addresses. Keep dispatch suspended through setup. Begin with three addresses and follow-ups disabled. Never include external prospects in this test. Record the precise candidate SHA-256, provider and plan, authorized recipients, allowed time and timezone, attachment, message copy, maximum submission count, approving operator and retention window in an access-controlled worksheet outside the repository.

## Provider preflight

Use the [personal Gmail setup guide](GMAIL_SETUP.md) and verify that the selected account actually qualifies for an app password. An administrator or account owner verifies both SMTP and IMAP, the mailbox identity, aliases and permitted volume. Check the host, port, TLS mode, username format, required folders and quota before approving a connection. If the provider is OAuth-only for either protocol, stop before adding the account. The owner enters credentials directly in Pigeon’s account form. [Other providers](PROVIDER_COMPATIBILITY.md)

## Initial acceptance

| Check | Procedure and passing evidence |
| --- | --- |
| SMTP/IMAP authentication | Use each endpoint's Test control. Record exact UTC timestamps and provider or Pigeon outcome codes. Authentication checks and submissions are authorized separately. |
| One personalized message per address | Use a synthetic list, unique per-recipient token and `[PIGEON INTERNAL TEST]` subject prefix. Preview each expanded subject and body. Freeze the three-to-five-member audience, set one active sender slot and cap the session at the approved count. Confirm Resumed status only when the operator and recipients are ready. |
| Sender and content | Review actual inbox receipt for every address. Verify sender and approved Reply-To, separate HTML and plain-text bodies, individual headers and PDF integrity by matching the original and received SHA-256. Record SMTP acceptance and confirmed arrival separately. |
| Reply and correlation | Two recipients reply to the actual message using their mail client. Verify the received timestamp, the matched conversation, the linkage to the exact send and no duplicate record after repeat sync. |
| Suppression and emergency stop | Suppress one controlled address and re-preview a draft to see its exclusion. Suspend dispatch before another approved internal draft is due and verify activity shows no new submissions. An in-flight transaction may still finish. Avoid intentionally creating an uncertain submission against a real provider. |
| Restart | Exit and reopen Pigeon. Check suspension and persisted recipient/reply state, provider health, suppression and attachment integrity. Reconcile every uncertain result before any resend. |

Record only outcomes, internal case labels, timezone-aware timestamps, sanitized headers/outcome codes, attachment hash and message counts in shared evidence. Keep address mappings, mailbox content and raw provider logs in the authorized private location. On auth, identity, suppression, unexpected delivery or provider warnings, suspend dispatch and reconcile before resuming.

## Professional composer visual acceptance

Use newly authorized, owner-controlled receiving addresses. Approve the exact message, sender, audience, attachment and submission cap before resuming dispatch. Include a personalized greeting, styled heading, company signature and logo, a managed inline image, a link to an approved test URL, a plain-text alternative and one synthetic PDF. Confirm the expanded result in each recipient’s preview and check one recipient at a time. Suspend dispatch after the approved initial submissions.

Record the receiving client and device. Check the actual received message at desktop width and on mobile where available. Compare the original and downloaded PDF using SHA-256, and verify the plain-text alternative from the received message source. Have an authorized recipient reply to the actual message and synchronize Pigeon. Confirm linkage and follow-up cancellation with dispatch suspended. A recipient-side copy of an earlier pilot attachment can be verified separately without another submission.

## Separately approved follow-up test

After successful initial acceptance, obtain approval for a new internal follow-up run with one nonresponding internal recipient, one replying internal recipient, and the smallest valid real schedule. Verify exactly one follow-up for the nonresponding recipient, zero for the respondent, and actual receipt timestamps. In an approved outage case, use a controlled mailbox or authorized provider-side interruption to verify stale inbox coverage defers the next follow-up. Distinguish this observation from the synthetic clock and loopback outage tests. Reconcile results, return dispatch to suspended, stop follow-ups and have the mailbox owner revoke temporary access as appropriate.
