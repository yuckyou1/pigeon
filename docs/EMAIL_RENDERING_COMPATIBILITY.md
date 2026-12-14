# Email rendering compatibility

Pigeon renders subject, body, signature, and personalization in Rust. Prepared campaigns retain the renderer version, sender, approved recipients, text, signatures, and attachment references needed to reproduce the preview. Renderer version 1 remains available for previously frozen mail. Version 2 supports richer typography, structured presentation tables, and inline images.

## Preview and received mail

Desktop and mobile previews show the same resolved email content at different widths. The plain-text and HTML views expose the alternatives before preparation. Pigeon renders HTML in a scriptless, isolated preview with network loads disabled. Previewed inline images come from checksum-verified workspace files. Rendered HTML contains local CID placeholders that the MIME builder replaces with message-specific identifiers at submission.

Formatting varies by client. Gmail supports many inline CSS properties and may ignore unsupported styles. Classic Outlook uses a Word-based engine with limited CSS support. Pigeon uses common system font fallbacks, basic alignment and spacing, and presentation tables for horizontal signatures. Test important layouts in the receiving client, particularly spacing and image sizing in Classic Outlook. [Gmail CSS support](https://developers.google.com/workspace/gmail/design/css) · [Microsoft email rendering guidance](https://learn.microsoft.com/en-us/dynamics365/customer-insights/journeys/email-troubleshoot-rendering)

## MIME and attachments

An email with HTML contains both UTF-8 plain text and HTML in `multipart/alternative`. A text-only email uses a plain-text body. When HTML refers to inline images, the HTML part and its images form `multipart/related` inside the alternative. Regular file attachments wrap the body in `multipart/mixed`. An image reused within a message has one inline part. The same image in a different message gets a different Content-ID. Pigeon verifies the managed file checksum and enforces the configured message size before submission. [MIME compound objects](https://www.rfc-editor.org/rfc/rfc2387.html) · [Content-ID URL format](https://www.rfc-editor.org/rfc/rfc2392.html)

Inline images use local PNG or JPEG files up to 1 MiB, with descriptive alternative text and explicit display dimensions. The composer removes external image sources when importing HTML. Inspect the plain-text alternative to confirm the message makes sense when a receiving client hides images.

## Verification scope

Automated rendering and message parsing cover Unicode, escaped variables, versioned legacy output, allowed styles, local embedded images, a separate PDF, and text-only output. This verifies Pigeon's rendering and MIME structure. Live visual acceptance of the upgraded composer in receiving clients requires a separately approved delivery test. The earlier live Gmail pilot applies to the previous production version. [Internal test plan](INTERNAL_MAILBOX_TEST_PLAN.md)
