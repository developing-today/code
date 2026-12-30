# Research Supplement: IETF RFC 4468 -- Message Submission BURL Extension

- **Batch**: `21513-b611` (`Track E`, cells `E808-E810`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - IETF RFC 4468 (Standards Track, May 2006; C. Newman, LEMONADE WG) -- https://www.rfc-editor.org/info/rfc4468/
  - IETF Datatracker (`draft-hansen-4468upd-mailesc-registry`, RFC 5248 update) -- https://datatracker.ietf.org/doc/draft-hansen-4468upd-mailesc-registry/05/

## 1. Protocol Scope and Advertisement Rules

RFC 4468 defines the `BURL` extension for the Message Submission protocol (RFC 4409, TCP port 587) so bandwidth-constrained clients can instruct a submission server to fetch message content directly from an external store (such as an IMAP server via URLAUTH) rather than re-uploading large payloads.

- **Submission-Only Constraint**: `BURL` extends Message Submission on port 587 and MUST NOT be advertised by a regular SMTP relay server on port 25 handling incoming mail from other relays.
- **EHLO Keyword and Arguments**: The `EHLO` keyword is `BURL`, followed by zero or more arguments. The only argument defined in RFC 4468 is `imap`, which MUST be advertised for clients to submit IMAP URLs; clients MUST ignore unknown arguments unless defined by a subsequent Standards Track RFC.

## 2. Transaction Semantics

The `BURL` SMTP verb replaces `DATA` within a mail transaction and is valid only after at least one successful `RCPT TO` command. The submission server resolves the referenced URL to obtain the message payload (supporting 8-bit and binary transfers alongside RFC 1652 / MIME conventions) and submits the resulting message without requiring the client to transmit the body over the client-to-MSA link.

## 3. Enhanced Status Codes and Trust Boundaries

RFC 4468 pairs `BURL` responses with RFC 3463 enhanced status codes (subsequently updated by RFC 5248's SMTP Enhanced Mail System Status Codes registry), including `X.7.8 Trust relationship required` when the submission server requires a pre-configured trust relationship with a third-party server before fetching remote message content. BURL clients MUST tolerate any valid SMTP response code regardless of explanatory text.
