# RFC 8187: Indicating Character Encoding and Language for HTTP Header Field Parameters

- **Batch**: `21513-b244` (`code-producer-seat`)
- **Track / Cells**: Track E (`E322`-`E324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Problem Addressed and Relationship to RFC 5987 / RFC 2231

HTTP header field parameters (such as `filename` in `Content-Disposition` or `title` in `Link`) historically use ASCII `token` or `quoted-string` syntax, which cannot reliably carry non-ASCII Unicode characters or language tags. RFC 8187 (J. Reschke, September 2017) obsoletes RFC 5987 and defines a constrained HTTP-safe profile of RFC 2231's extended parameter syntax.

Key differences from MIME RFC 2231 and Historic RFC 5987:

1. **Mandatory UTF-8**: Producers MUST use `UTF-8` (RFC 3629), and recipients MUST support `UTF-8`. RFC 8187 drops RFC 5987's mandatory `ISO-8859-1` support requirement.
2. **Explicit charset required**: Unlike RFC 2231, omitting the character encoding name is not permitted.
3. **No parameter continuations or RFC 2047 encoded-words**: HTTP does not impose MIME line-length limits, so RFC 2231 multi-line continuations (`name*0=...; name*1=...`) and deprecated RFC 2047 encoded-words are excluded.

## 2. Wire Syntax (`ext-value`)

Extended parameters use a trailing asterisk (`*`) on the parameter name paired with `ext-value`:

```text
ext-value   = charset "'" [ language ] "'" value-chars
```

- **`charset`**: `UTF-8` (case-insensitive).
- **`language`**: Optional BCP 47 language tag (may be empty, producing `UTF-8''...`).
- **`value-chars`**: Octets in `attr-char` (ASCII alphanumerics plus `!`, `#`, `$`, `&`, `+`, `-`, `.`, `^`, `_`, `` ` ``, `|`, `~`) appear literally; all other octets of the UTF-8 sequence MUST be percent-encoded per RFC 3986 Section 2.1.

Example (`Link` header from RFC 8288 using RFC 8187):

```http
Link: </TheBook/chapter4>; rel="next"; title*=UTF-8'de'n%c3%a4chstes%20Kapitel
```

## 3. Precedence and Registered Adopters

- **Dual-parameter fallback**: When a header includes both a plain fallback parameter and its `*` counterpart (e.g., `filename="fallback.txt"; filename*=UTF-8''...` or `title` and `title*`), specifications such as RFC 6266 and RFC 8288 direct recipients to prefer the `*` parameter after RFC 8187 decoding, falling back to the non-extended value only on decode error or lack of support.
- **Header adopters (Appendix B)**: `Content-Disposition` (RFC 6266), `Link` (RFC 8288), `Authorization` for HTTP Digest Authentication (RFC 7616), and `Authentication-Control` (RFC 8053).

## 4. Sources

- RFC 8187: Indicating Character Encoding and Language for HTTP Header Field Parameters: https://www.rfc-editor.org/info/rfc8187/
- RFC 8288: Web Linking (Section 3.4 / 3.5 RFC 8187 usage): https://httpwg.org/specs/rfc8288.html
