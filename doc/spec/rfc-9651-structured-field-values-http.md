# RFC 9651: Structured Field Values for HTTP

## Document Metadata

| Field                | Value                                                             |
| -------------------- | ----------------------------------------------------------------- |
| RFC Number           | RFC 9651                                                          |
| Title                | Structured Field Values for HTTP                                  |
| Category             | Standards Track (Proposed Standard)                               |
| Obsoletes            | RFC 8941                                                          |
| Published            | September 2024                                                    |
| Authors              | M. Nottingham (Cloudflare), P-H. Kamp (The Varnish Cache Project) |
| Working Group / Area | HTTP (HTTPBIS) / Web and Internet Transport (WIT)                 |
| Stream               | IETF                                                              |
| DOI                  | 10.17487/RFC9651                                                  |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9651/                          |

## 1. Overview and Strict Processing Model

RFC 9651 defines a uniform abstract data model and concrete textual HTTP serialization for HTTP header and trailer fields ("Structured Fields", "Structured Headers", and "Structured Trailers"), obsoleting RFC 8941. It eliminates bespoke per-header parsers and enables future HTTP versions to adopt alternative binary wire encodings without redefining field semantics.

A foundational design principle is **intentionally strict processing** (Section 1.1): parsing and serialization are specified as step-by-step algorithms where the sole error-handling action is failing the entire operation. On parse failure, a recipient MUST either ignore the entire field value (as if absent) or treat the HTTP message as malformed. Individual field specifications are prohibited from loosening this requirement.

## 2. Top-Level Containers and Parameters

Every Structured Field MUST declare its top-level type as one of three structures:

| Top-Level Type | Semantics & Wire Serialization                                                                                                                                                                           | Minimum Parser Limits                       |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| **List**       | Ordered array of Items or Inner Lists separated by `,` and optional whitespace; empty List omits the field entirely                                                                                      | >= 1024 members; Inner Lists >= 256 members |
| **Dictionary** | Ordered map of unique lowercase keys to Items or Inner Lists separated by `,`; duplicate keys keep only the last instance; Boolean `true` omits `=?1` on serialization; empty Dictionary omits the field | >= 1024 key/value pairs; keys >= 64 chars   |
| **Item**       | Single bare item plus optional ordered Parameters                                                                                                                                                        | >= 256 parameters per Item/Inner List       |

- **Inner Lists**: Space-delimited arrays of Items wrapped in parentheses `(...)`; both inner Items and the Inner List itself can carry Parameters.
- **Parameters**: Ordered key-value maps appended with `;key=value` (omitting `=?1` for Boolean `true` on serialization); parameter values are bare items only (never nested parameters). Duplicate parameter keys overwrite earlier entries (last wins).
- **Keys**: Begin with lowercase ASCII alpha (`a-z`) or `*`, followed by `a-z`, `0-9`, `_`, `-`, `.`, or `*`. Uppercase characters are forbidden.
- **Line folding / multiple field lines**: Parsers MUST combine matching field lines in the same section with `,` per RFC 9110 Section 5.2. Lists and Dictionaries split safely across lines only at top-level member boundaries; individual Items (Tokens, Integers, Decimals, Byte Sequences) cannot be split across lines.

## 3. Bare Item Data Types

RFC 9651 defines eight bare item types (adding **Date** and **Display String** over RFC 8941):

| Bare Item Type                   | Wire Syntax                           | Range / Minimum Parser Support                                                                                                                 |
| -------------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| **Integer**                      | `["-"] 1*15DIGIT`                     | `-999,999,999,999,999` to `999,999,999,999,999` (15 digits, IEEE 754 safe)                                                                     |
| **Decimal**                      | `["-"] 1*12DIGIT "." 1*3DIGIT`        | <= 12 integer digits, <= 3 fractional digits; serializer rounds half-to-even                                                                   |
| **String**                       | `"..."` (printable ASCII `%x20-%x7E`) | Only `"` and `\` may be backslash-escaped; >= 1024 decoded chars                                                                               |
| **Token**                        | `(ALPHA / "*") *(tchar / ":" / "/")`  | Short ASCII identifier; >= 512 chars; new fields encouraged to prefer String                                                                   |
| **Byte Sequence**                | `:<base64>:` (RFC 4648 Section 4)     | Serializer pads with `=` and zero pad bits; parser >= 16384 decoded octets                                                                     |
| **Boolean**                      | `?1` (true) / `?0` (false)            | Omitted when `true` in Dictionary members and Parameters                                                                                       |
| **Date** (new in 9651)           | `@<sf-integer>`                       | Delta seconds from `1970-01-01T00:00:00Z` (no leap seconds); years 1..9999 (`-62,135,596,800` to `253,402,214,400`)                            |
| **Display String** (new in 9651) | `%"..."`                              | UTF-8 Unicode scalar values (no surrogates `U+D800..U+DFFF`); `%`, `"`, `%x00-1f`, `%x7f-ff` percent-encoded with **lowercase** hex (`%c3%bc`) |

## 4. Key Changes from RFC 8941

- Added the **Date** (`@...`) and **Display String** (`%"..."`) bare item types.
- Moved ABNF grammar to an informative appendix (Appendix C); where ABNF and the Section 4 algorithms disagree, the algorithms take precedence.
- Stopped encouraging ABNF in definitions of new Structured Fields.
- Refined parse failure handling (Section 4.2) and added backward-compatibility guidance for fields referencing RFC 8941 (Section 2.4).
- Added a **"Structured Type"** column (`Dictionary`, `List`, or `Item`) to the IANA **HTTP Field Name Registry** and backfilled 10 existing fields (`Accept-CH`, `Cache-Status`, `CDN-Cache-Control`, `Cross-Origin-Embedder-Policy`, `Cross-Origin-Embedder-Policy-Report-Only`, `Cross-Origin-Opener-Policy`, `Cross-Origin-Opener-Policy-Report-Only`, `Origin-Agent-Cluster`, `Priority`, `Proxy-Status`).

## 5. Security and Implementation Guidance

- **Resource limits**: Enforce bounded field and header-section sizes above the required minimums to prevent memory exhaustion.
- **Display String sanitization**: Display Strings can carry arbitrary Unicode scalar values including control characters (`NUL`), unassigned code points, or homoglyphs; filter/escape untrusted Display Strings and apply PRECIS (RFC 8264) or UTR #36 before rendering.
- **Preserve Token vs. String distinction and map ordering**: Implementations MUST expose Dictionaries and Parameters by both index and key and MUST NOT conflate Tokens with Strings.
- **Conformance testing**: Validate parser and serializer behavior against the community test suite at `https://github.com/httpwg/structured-field-tests`.
