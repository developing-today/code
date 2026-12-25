# RFC 2231: MIME Parameter Value Continuations, Character Sets, and Language Extensions

- **Batch**: `21513-b313` (`Track C`, cells `C415`-`C417`)
- **Primary Source**: https://www.rfc-editor.org/rfc/rfc2231.html
- **Info Page**: https://www.rfc-editor.org/info/rfc2231/
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Motivation (Obsoletes RFC 2184)

RFC 2231 (November 1997, N. Freed and K. Moore) solves two limitations in structured MIME headers (`Content-Type`, `Content-Disposition`) where RFC 2047 `encoded-word` tokens are prohibited: (1) wrapping long parameter values across multiple lines without exceeding MIME line limits, and (2) declaring character set and language metadata for non-ASCII parameter values such as attachment filenames.

## 2. Parameter Value Continuations

Long parameter values are split into zero-indexed numbered segments by appending `*0`, `*1`, `*2`, ... to the parameter name:

- Recipients reassemble segments in ascending numeric order (`0`, `1`, `2`, ...) with no implicit spaces inserted between segments.
- IMAP4 servers (RFC 2060 / IMAP4rev1) SHOULD decode parameter value continuations when synthesizing `BODY` and `BODYSTRUCTURE` responses.

## 3. Character Set and Language Encoding (`param*=`)

An extended parameter name ends with a trailing asterisk (`*`), and its value is a token containing three single-quote-delimited parts:

```text
param*=charset'language'value-chars
```

- **`charset`**: Character encoding of the octet stream (e.g., `UTF-8` or `iso-8859-1`).
- **`language`**: Optional language tag (may be empty, yielding two consecutive single quotes such as `UTF-8''...`).
- **`value-chars`**: Octets outside `attr-char` are percent-encoded (`%HH`, accepting both upper- and lower-case hex digits). For example: `title*=UTF-8''%c2%a3%20and%20%e2%82%ac%20rates`.
- **Combining Continuations and Encoding**: When a continued parameter uses charset/language encoding, the trailing `*` appears on encoded segments (e.g., `filename*0*=UTF-8''...; filename*1*=...`). The `charset'language'` prefix MUST appear on the first segment (`*0*`), including both single-quote delimiters even if charset or language is empty, and is NOT repeated on subsequent segments.

## 4. Encoded-Word Language Extension and HTTP Profile Notes

- **RFC 2047 Extension**: RFC 2231 updates RFC 2047 `encoded-word` ABNF to allow an optional `*language` suffix on the charset: `=?charset*language?encoding?encoded-text?=` (for example, `=?US-ASCII*EN?Q?Keith_Moore?=`).
- **HTTP Profile (RFC 5987 / RFC 8187)**: HTTP headers adopt RFC 2231's `param*=charset'lang'value` syntax (requiring `UTF-8` support and disallowing empty charset) while explicitly forbidding MIME parameter continuations (`*0`, `*1`), since HTTP does not impose MIME's 78-octet line limit.

## 5. Operational Invariants for Spec-Gen Tooling

- Emit `filename*=UTF-8''...` (RFC 2231 / RFC 8187) rather than RFC 2047 `=?...?=` for non-ASCII `Content-Disposition` filenames, optionally pairing with an ASCII fallback `filename="..."` for legacy clients.
- Do not emit `*0`/`*1` continuations in HTTP headers; reserve continuations strictly for MIME/email transports.
