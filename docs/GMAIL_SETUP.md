# Personal Gmail setup for the internal pilot

The supplied provider is Gmail. The account is believed to be personal Gmail. Verify account eligibility privately before attempting a connection. Use a dedicated test identity and enter the app password only in Pigeon’s secure account configuration. Keep dispatch suspended throughout setup.

| Pigeon field | Personal Gmail setting |
| --- | --- |
| SMTP host and security | `smtp.gmail.com`, port `465`, TLS. Port `587`, STARTTLS is the documented alternative. |
| IMAP host and security | `imap.gmail.com`, port `993`, TLS. Select `INBOX` for the internal reply test. |
| Username | The same full Gmail address in both endpoint configurations. Use the authenticated address as the test sender. |
| Authentication | Use a Google-issued app password for eligible accounts with 2-Step Verification. Google prefers OAuth, which this Pigeon build does not implement. A standard Google Account password cannot be used. |
| Sending limits | Google documents temporary restrictions when a personal account sends more than 500 emails in a day or sends one email to more than 500 recipients. These are service ceilings, not a permitted pilot cadence. The approved internal test stays at three to five recipients. |

Personal Gmail has IMAP enabled automatically under Google’s current consumer policy. App passwords may be unavailable for organizational accounts, Advanced Protection, or 2-Step Verification configured only with security keys. If unavailable, stop and use a separately approved compatible mailbox. Keep 2-Step Verification and provider policy intact. Google revokes existing app passwords when the account password changes. [Gmail client setup](https://support.google.com/mail/answer/7126229) · [Google app passwords](https://support.google.com/accounts/answer/185833) · [Personal Gmail limits](https://support.google.com/mail/answer/22839)

1. In Google Account, open **Security & sign-in** and enable **2-Step Verification** if the account supports it. Then open **App passwords** and create one for Pigeon. [Google’s 2-Step Verification instructions](https://support.google.com/accounts/answer/185839) · [Google’s app-password instructions](https://support.google.com/accounts/answer/185833)
2. After connection approval, open **Email Accounts**, choose **Add account** and select **Gmail (personal)**. Use the authenticated Gmail address as the sender. Pigeon fills in the recommended server settings. **Advanced server settings** lets you inspect or change them. [Official server endpoints](https://developers.google.com/workspace/gmail/imap/imap-smtp#server-addresses-and-ports)
3. The owner enters the app password directly into Pigeon’s **Google app password** field. The new-account wizard uses that value for both endpoints by default. After saving, click **Test both connections** and check each result. Credentials should remain out of chat, terminal commands and files.
4. Follow the [internal acceptance plan](INTERNAL_MAILBOX_TEST_PLAN.md) after a separate delivery approval. Verify Reply-To against an actual received message. Revoke the temporary app password after the pilot when it is no longer needed.
