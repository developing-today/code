# Research Supplement: RFC 9755 -- IMAP Support for UTF-8

- **Batch / Cell**: `21513-b421` / Track C (`C559-C561`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [RFC 9755: IMAP Support for UTF-8 (P. Resnick, J. Yao, A. Gulbrandsen, March 2025, Proposed Standard)](https://www.rfc-editor.org/info/rfc9755/)

## 1. Protocol Scope and Capabilities

Part of the Email Address Internationalization (EAI, RFC 6530) suite, RFC 9755 extends IMAP (RFC 3501 / RFC 9051) to support UTF-8 (RFC 3629) in internationalized message headers (RFC 6532) and UTF-8 mailbox names. It defines two server capabilities:

- **`UTF8=ACCEPT`**: Server supports UTF-8 headers and mailbox names once the client enables the extension.
- **`UTF8=ONLY`**: Server requires UTF-8 support and implicitly includes `UTF8=ACCEPT` (a server advertises at most one of `UTF8=ACCEPT` or `UTF8=ONLY`, never both). Clients always issue `ENABLE UTF8=ACCEPT` -- never `ENABLE UTF8=ONLY`.

## 2. Mailbox Naming, `APPEND`, and `message/global` Rules

- **Mailbox Name Restrictions**: UTF-8 mailbox names MUST comply with Net-Unicode (RFC 5198 Section 2) and MUST NOT contain control characters (`U+0000`-`U+001F`, `U+0080`-`U+009F`), `DEL` (`U+007F`), line separator (`U+2028`), or paragraph separator (`U+2029`).
- **Pre-Enablement `APPEND` Guard**: If a server supports `UTF8=ACCEPT` and the client has not issued `ENABLE UTF8=ACCEPT`, the server MUST reject with `NO` any `APPEND` command containing 8-bit characters in message header fields.
- **`message/global` Body Structure**: Under IMAP4rev1 with `UTF8=ACCEPT`, servers MAY treat `message/global` (RFC 6532) like `message/rfc822` when computing `BODYSTRUCTURE` or follow RFC 3501, and clients MUST accept both forms. Under IMAP4rev2 with `UTF8=ACCEPT`, servers MUST follow RFC 9051.

## 3. Relevance to `developing-today/code`

RFC 9755 highlights crisp capability-negotiation and Unicode-hygiene practices: explicit opt-in gating (`ENABLE UTF8=ACCEPT`), mutual exclusivity of capability flags (`ACCEPT` vs. `ONLY`), and strict disallow-lists for control/separator code points in identifiers.

## 4. Verification Checklist for Integrator

- Verify the RFC Editor URL resolves and matches RFC 9755.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
