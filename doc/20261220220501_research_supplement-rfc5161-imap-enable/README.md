# Research Supplement: IETF RFC 5161 -- The IMAP ENABLE Extension

- **Batch / Track**: `21513-b462` / Track C (`C613-C615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - A. Gulbrandsen, A. Melnikov, "The IMAP ENABLE Extension", IETF RFC 5161 (Standards Track / Proposed Standard, March 2008): https://www.rfc-editor.org/info/rfc5161/

## 1. Problem Solved: Safe Unsolicited Extension Responses

Several IMAP extensions permit servers to send unsolicited extension-specific responses, but a server cannot safely emit such responses until it knows the client understands that extension and will not fail parsing them. Prior to RFC 5161, extensions relied on implicit command side effects -- for example, `CONDSTORE` (RFC 4551) waited for a `SELECT` or `FETCH` parameter, and `ANNOTATE` relied on `FETCH` side effects.

## 2. Capability Advertisement and Explicit Activation

- **Server advertisement**: An IMAP server supporting this extension includes `ENABLE` in its `CAPABILITY` list.
- **Explicit client opt-in**: Clients issue the `ENABLE` command with one or more extension capability names to inform the server explicitly that those extensions are supported on the current connection.
- **Selective applicability**: Most IMAP extensions do not require explicit enabling; `ENABLE` is specifically intended for extensions whose unsolicited server responses or behavioral changes require prior client consent (such as `CONDSTORE`, `QRESYNC` in RFC 7162, or `UTF8=ACCEPT`).

## 3. Grammar and Integration Context

- Formal ABNF syntax augments RFC 3501 using RFC 5234 conventions.
- In modern IMAP deployments (including IMAP4rev2 / RFC 9051), explicit capability negotiation via `ENABLE` cleanly separates session feature activation from mailbox-level commands like `SELECT` and `FETCH`.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No mail client/server implementation or build files are modified.
