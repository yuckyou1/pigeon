# Controlled outreach pilot runbook

Complete the [internal mailbox acceptance](INTERNAL_MAILBOX_TEST_PLAN.md) before requesting a separate external pilot. Assign a primary operator, a backup operator, a provider administrator and an incident owner. Approve the exact sender, audience, message, attachment, business-hour schedule, permitted send rate, eligibility review, backup location and credential retention. Use an encrypted Windows device.

## Prepare and approve

1. Start with a staging mailbox and internal test audience. Confirm dispatch is suspended. Create separate SMTP and IMAP configuration, test both, and check fresh inbox coverage. Keep any app password in the application's credential input or the approved password manager.
2. Review source, eligibility and accuracy for approximately 10 to 20 approved recipients. Import only the authorized CSV or XLSX shortlist, review deduplication and errors, and apply the current Do not contact registry. Verify that permanent bounces and opt-outs remain represented.
3. Prepare a template with sender identity, a visible actionable opt-out, safe fallbacks and the intended attachment. Review resolved subject, message, actual recipient and attachment for several contacts. Bind a lead or CRM stage only when the business activity supports it.
4. Set a narrow sending window and conservative account-wide cap agreed with the provider administrator. Start with automated follow-ups disabled. Verify the frozen audience and message, record the approver and review time, launch the execution, and explicitly resume dispatch while observing the initial submissions.

## Monitor and stop

Review SMTP acceptance, retry and uncertain counts and check Inbox coverage. Compare accepted records to provider activity when authorized. Review replies, permanent bounces, ambiguous inbound mail and opt-outs. Keep a protected incident and suppression log. Before permitting follow-ups, verify fresh inbox coverage and demonstrate a stop on a human reply and opt-out with internal recipients.

Use **Emergency stop** on an unexplained metric change, provider outage, credentials issue, uncertain job, misdirected content or unexpected recipient. Capture the job and execution identifiers and preserve redacted diagnostics under restricted access. A paused process may have an already authorized transfer. Consult provider evidence before closing an uncertain attempt or recording external acceptance. Default to **Close without resending** when another submission is unauthorized. Re-authorizing a resend requires documented owner approval and acknowledgement of duplicate risk.

## Backup, restore and close

With dispatch suspended and no active transfer or inbox sync, create a backup after reviewing the plaintext warning. Save in an approved encrypted location with restrictive access. Validate restore in a designated test workspace. Verify suppressions, exact accepted and uncertain counts, workspace integrity and cleared credential and inbox coverage before considering reactivation. Check the app again after restart. At closeout, export only approved records, protect or delete copies under the retention policy, revoke unused app passwords, and document provider behavior and open issues.
