# RFC 2047: MIME Part Three -- Message Header Extensions for Non-ASCII Text

- **Batch**: `21513-b311` (`Track C`, cells `C412`-`C414`)
- **Primary Source**: https://www.rfc-editor.org/rfc/rfc2047.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Encoded-Word Syntax

RFC 2047 (November 1996, K. Moore) defines the `encoded-word` representation for embedding non-ASCII text inside US-ASCII Internet message headers:

```text
encoded-word = "=?" charset "?" encoding "?" encoded-text "?="
```

- **`charset`**: Identifies the character encoding of the original bytes (for modern systems, `UTF-8`; legacy mail may still emit `ISO-8859-1` or `ISO-2022-JP`).
- **`encoding`**: Single-letter transfer encoding, case-insensitive:
  - **`B`**: Base64 encoding of the charset byte stream.
  - **`Q`**: Quoted-Printable variant tailored for headers (spaces may be encoded as `_`, and header-sensitive characters are hex-escaped as `=XX`).
- **`encoded-text`**: Strictly US-ASCII characters without whitespace or `?`.

## 2. Length Limits and Line Folding

- **75-Character Maximum**: An individual `encoded-word` MUST NOT exceed **75 characters** in total length, including `=?`, `charset`, `encoding`, delimiters, and `?=`.
- **Splitting and Folding**: Longer text MUST be split across multiple `encoded-word` tokens separated by linear/folding whitespace (`CRLF` followed by a space or tab). An `encoded-word` must never be split mid-token across a line break, and multi-octet characters (e.g., UTF-8 code points) must remain intact within a single `encoded-word`.
- **Whitespace Separation**: An `encoded-word` must be separated from adjacent plain text by whitespace (e.g., `Hello =?UTF-8?Q?World?=`, never `Hello=?UTF-8?Q?World?=`).

## 3. Permitted and Prohibited Header Positions

RFC 2047 strictly restricts where an `encoded-word` may appear because `encoded-word` tokens are parsed as `atom`s:

- **Allowed**: Unstructured headers (`Subject`, `Comments`, `Keywords`), `Content-Description`, and the human-readable display-name phrase of address headers (`From`, `To`, `Cc`, `Bcc`, `Reply-To`, `Sender`).
- **Prohibited**:
  - MUST NOT appear in any portion of an `addr-spec` (the local-part or domain of an email address; internationalized email addresses require RFC 6531/6532).
  - MUST NOT appear inside a `quoted-string`.
  - MUST NOT be used for structured MIME header parameter values such as `Content-Type` `name=` or `Content-Disposition` `filename=` (use RFC 2231 parameter value encoding instead).

## 4. Operational Invariants for Spec-Gen Tooling

- Guard encoders against double-encoding already-encoded `=?...?=` strings.
- Enforce the 75-character cap at UTF-8 code-point boundaries before emitting each `encoded-word`, and route `Content-Disposition` / `Content-Type` parameters to RFC 2231 rather than RFC 2047.
