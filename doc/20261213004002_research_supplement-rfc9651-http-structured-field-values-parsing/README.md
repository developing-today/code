# Track C Supplement (C112-C114): RFC 9651 Structured Field Values for HTTP -- Types, Dates, Display Strings & Strict Parsing

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, HTTP, Transport & Edge Protocols) -- `C112`, `C113`, `C114`
- **Created**: 2026-12-13T00:40:00Z

## 1. Scope & Motivation

Legacy HTTP headers each invented ad-hoc ABNF grammars with inconsistent
quoting, whitespace, and error-recovery behavior, causing parser differentials
and security bugs across proxies and servers. **RFC 9651** (September 2024,
obsoleting RFC 8941) defines **Structured Field Values for HTTP**: a small,
strict, algorithmically specified set of data types and parsers for modern HTTP
headers and trailers (such as `Priority`, `Cache-Status`, `Signature-Input`,
and `Capsule-Protocol`).

## 2. Top-Level Structures & Bare Item Types (`C112`)

Every Structured Field declares exactly one top-level structure: **List**,
**Dictionary**, or **Item** (each optionally carrying `;key=val` Parameters).
RFC 9651 expands RFC 8941's Bare Items with **Dates** and **Display Strings**:

| Bare Item Type                       | Wire Syntax Example                  | Key Constraint                                                             |
| ------------------------------------ | ------------------------------------ | -------------------------------------------------------------------------- |
| **Integer / Decimal**                | `42`, `-3.141`                       | 15-digit max integer; decimal limited to 12 integer + 3 fractional digits  |
| **String / Token**                   | `"hello"`, `foo/bar`                 | ASCII printable only (`String`); identifier syntax (`Token`)               |
| **Byte Sequence**                    | `:cHJldGVuZCB0aGlzIGlzIGJpbmFyeQ==:` | Standard Base64 wrapped in colons (`:`)                                    |
| **Boolean**                          | `?1`, `?0`                           | True (`?1`) or False (`?0`); boolean `true` parameters omit `=?1`          |
| **Date (new in RFC 9651)**           | `@1659578233`                        | Integer Unix seconds prefixed with `@`                                     |
| **Display String (new in RFC 9651)** | `%"Hello %c3%bc"`                    | UTF-8 string with lowercase percent-encoding for non-ASCII / special bytes |

## 3. Strict Fail-Closed Parsing & Canonical Serialization (`C113`)

- **No Partial Recovery**: RFC 9651 specifies exact step-by-step parsing
  algorithms (Section 4.2). If ANY syntax error occurs anywhere in a field
  value, the parser MUST fail the entire field rather than attempting best-effort
  recovery, eliminating proxy/origin parser-differential smuggling.
- **Deterministic Serialization**: Section 4.1 defines canonical serialization
  (no trailing whitespace, normalized boolean parameters, exact Base64 padding),
  making Structured Fields directly usable in cryptographic signatures (e.g.,
  RFC 9421 HTTP Message Signatures).
- **Duplicate Dictionary Keys**: When parsing a Dictionary, duplicate keys
  overwrite earlier entries with the last value rather than throwing an error.

## 4. Adoption & Migration Guidance (`C114`)

- **Prefer Structured Fields for All New Headers**: New internal and public
  HTTP headers/trailers should be declared as RFC 9651 Lists, Dictionaries, or
  Items so every language ecosystem can parse them with off-the-shelf compliant
  libraries instead of hand-rolled regexes.
- **RFC 8941 Interop**: Only emit the new `Date` (`@...`) or `Display String`
  (`%"..."`) types when downstream consumers are known to support RFC 9651,
  since strict RFC 8941 parsers will reject unknown bare item prefixes.

## 5. Primary References

- IETF RFC 9651 -- Structured Field Values for HTTP (September 2024, obsoletes RFC 8941):
  https://www.rfc-editor.org/info/rfc9651/
- IETF Datatracker (`draft-ietf-httpbis-sfbis-06`):
  https://datatracker.ietf.org/doc/draft-ietf-httpbis-sfbis/06/
