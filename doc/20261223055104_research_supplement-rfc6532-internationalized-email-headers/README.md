# Research Supplement: RFC 6532 -- Internationalized Email Headers

- **Track / Cells**: Track E (`E757-E759`)
- **Batch**: `21513-b570` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [RFC 6532: Internationalized Email Headers](https://www.rfc-editor.org/info/rfc6532/) (A. Yang, S. Steele, N. Freed; Standards Track; February 2012; obsoletes RFC 5335; updates RFC 2045)
  - [RFC Editor EAI Subject Index](https://www.rfc-editor.org/subjects/eai/)

## 1. Purpose and Relation to RFC 5322 / RFC 2045

Internet mail (RFC 5322) originally restricted message headers to 7-bit US-ASCII. RFC 6532 extends the RFC 5322 ABNF so header field values can carry raw UTF-8 strings (`<UTF8-non-ascii>`) directly while remaining backwards-compatible with plain ASCII strings, and updates RFC 2045 MIME rules for 8-bit message encapsulation.

## 2. Core Header and MIME Changes

### 2.1 UTF-8 Extensions to RFC 5322 Syntax

RFC 6532 permits `<UTF8-non-ascii>` octets (values above `0x7F` forming valid UTF-8 sequences) across:

- **Unstructured text** (for example, `Subject:` and `Content-Description:`).
- **Atom constructs**, including mailbox local-parts, `Message-ID`s, and addresses inside `Received:` header `for` clauses.
- **Quoted strings** and comments in header fields.

Plain ASCII header values remain fully valid and unchanged under RFC 5321 and RFC 5322. Unicode normalization considerations reference UAX #15.

### 2.2 Line Length Limit Shift (Characters to Octets)

RFC 5322 Section 2.1.1 limits lines to 998 characters (and recommends 78). Because multi-byte UTF-8 characters occupy 2 to 4 octets, RFC 6532 redefines the hard line limit as **998 octets** so wire-level line buffers and SMTP line limits remain bounded.

### 2.3 MIME Updates and `message/global`

- **Relaxed MIME encoding restrictions**: Updates RFC 2045 to allow 8-bit data in MIME `message/*` subparts when transported over an 8-bit-clean channel (`8BITMIME` + `SMTPUTF8`).
- **`message/global` media type**: Introduces `message/global`, analogous to `message/rfc822`, for encapsulating complete internationalized email messages that contain UTF-8 headers.
- **MIME encoded-words**: RFC 2047 encoded-words remain valid where needed, though RFC 6532 enables native UTF-8 headers when `SMTPUTF8` is negotiated.

## 3. Implementation Takeaways

1. **Octet-aware line folding**: Mail serializers emitting RFC 6532 headers must count UTF-8 **bytes** (not Unicode scalar values) against the 998-octet ceiling and never fold mid-codepoint.
2. **Transport gating**: Emitting raw UTF-8 headers requires `SMTPUTF8` (RFC 6531) and `8BITMIME` (RFC 6152) on the wire; otherwise messages must not be transmitted unencoded to legacy 7-bit MTAs.
