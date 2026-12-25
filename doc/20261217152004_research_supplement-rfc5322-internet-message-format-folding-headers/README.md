# RFC 5322: Internet Message Format -- Lexical Rules, Line Limits, and Header Folding

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track C (`C403`-`C405`)
- **Primary Source**:
  - P. Resnick, _Internet Message Format_, IETF Standards Track, RFC 5322 (October 2008; obsoletes RFC 2822): https://www.rfc-editor.org/info/rfc5322/

## 1. Envelope vs. Message Content & US-ASCII Lexical Basis

RFC 5322 defines the syntax of Internet electronic mail **message contents** (header fields followed by an optional body separated by an empty `CRLF` line), explicitly distinct from the SMTP transmission **envelope** specified in RFC 5321.

- **Character set**: Conformant RFC 5322 messages consist strictly of 7-bit US-ASCII characters with octet values `1` through `127` (excluding `NUL` `0x00`; non-ASCII extensions are layered via MIME or RFC 6532 SMTPUTF8).
- **CRLF line discipline**: `CR` (`0x0D`) and `LF` (`0x0A`) **MUST only occur together as `CRLF`** and MUST NOT appear independently in header fields or body lines.

## 2. Line Length Limits & Header Folding / Unfolding (Sections 2.1.1 & 2.2.3)

- **Line length bounds**: Every line in a message **MUST be at most 998 characters** excluding `CRLF`, and **SHOULD be at most 78 characters** excluding `CRLF`.
- **Folding**: Long header fields may be split across multiple lines by inserting a `CRLF` immediately before any whitespace (`WSP`, i.e., `SP` or `HTAB`) where folding whitespace (`FWS`) is permitted by the field grammar.
- **Unfolding**: Parsers unfold a header field by removing any `CRLF` immediately followed by `WSP` (retaining the `WSP` itself). An unfolded header field has no normative maximum length and MUST be evaluated syntactically and semantically in its unfolded form.

## 3. Structured Header Tokens, CFWS, and Core Header Fields (Section 3)

- **Atoms & Specials**: Structured header bodies tokenize around `atext` (printable US-ASCII excluding `specials`) and `dot-atom`; runs of `FWS`, parenthesized comments, or `CFWS` between tokens are semantically equivalent to a single space.
- **Quoted-pairs**: Backslash escaping (`\`) is only semantically special inside `quoted-pair` contexts (`ccontent`, `qcontent`, and obsolete `obs-dtext`); elsewhere a literal `\` is not invisible.
- **Required & origination fields (Section 3.6)**:
  - Every valid message MUST contain an origination `Date:` field and a `From:` field (author mailbox(es)).
  - If `From:` contains multiple mailboxes, a single-mailbox `Sender:` field (identifying the transmitting agent) MUST also be present.
  - Threading and identification rely on `Message-ID:`, `In-Reply-To:`, and `References:` (`msg-id` angle-bracketed `id-left@id-right`).

## 4. Verification Checklist for Email & Message Parsers

- Reject bare `CR` or bare `LF` octets and enforce the 998-character line ceiling on emission (folding structured headers at `FWS` boundaries within 78 characters).
- Always unfold (`CRLF WSP -> WSP`) before header parsing, signature canonicalization (e.g., DKIM relaxed header canonicalization), or address extraction.
- Validate `From:` vs. `Sender:` cardinality rules and avoid treating arbitrary `\` outside quoted strings/comments as an escape character.
  - P. Resnick, *Internet Message Format*, IETF Standards Track, RFC 5322 (October 2008; obsoletes RFC 2822): https://www.rfc-editor.org/info/rfc5322/
