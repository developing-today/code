# RFC 8941: Structured Field Values for HTTP

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b212` / Track C (`C280`-`C282`)
- **Primary References**:
  - M. Nottingham, P-H. Kamp, _Structured Field Values for HTTP_, IETF RFC 8941, Proposed Standard, February 2021 (`https://www.rfc-editor.org/info/rfc8941/`, `https://httpwg.org/specs/rfc8941.html`).
  - Successor note: Obsoleted in September 2024 by RFC 9651 (`https://www.rfc-editor.org/info/rfc9651/`), which preserves backward compatibility with RFC 8941 while adding `Date` and `Display String` bare item types.

## 1. Data Model and Top-Level Types

RFC 8941 defines a strict, uniform wire syntax and deterministic parsing/serialization algorithms for HTTP header and trailer fields. Every Structured Field is declared as one of three top-level types:

1. **Lists (`sf-list`)**: Ordered arrays whose members are Items or Inner Lists, separated by commas and optional whitespace (`OWS "," OWS`). An empty List is represented by omitting the field entirely (default empty value).
2. **Dictionaries (`sf-dictionary`)**: Ordered maps of lowercase keys (`key=value`, no whitespace around `=`) to Items or Inner Lists, comma-separated. As with Lists, an empty Dictionary is serialized by omitting the field.
3. **Items (`sf-item`)**: A single Bare Item optionally followed by Parameters.

- **Inner Lists**: Parenthesized, space-delimited arrays of Items (e.g., `("foo" "bar");lvl=5`) that may appear as members of a List or Dictionary.
- **Parameters**: Ordered key/value maps appended to an Item or Inner List using `;key=value` syntax. On serialization, Boolean `true` values in Dictionary members and Parameters omit `=?1` (serialized as bare key `b` or `;valid`), while parsers MUST still accept explicit `=?1`.

## 2. Six Bare Item Types (RFC 8941)

1. **Integers (`sf-integer`)**: Signed integers from `-999,999,999,999,999` to `999,999,999,999,999` inclusive (up to 15 decimal digits) for IEEE 754 double-precision interoperability. Larger integers must be encoded as Strings, Byte Sequences, or scaled Integers.
2. **Decimals (`sf-decimal`)**: Signed fixed-precision numbers with at most 12 integer digits and 3 fractional digits.
3. **Strings (`sf-string`)**: Double-quoted printable ASCII strings (`\` and `"` escaped).
4. **Tokens (`sf-token`)**: Short unquoted identifiers starting with an ASCII alpha or `*`.
5. **Byte Sequences (`sf-binary`)**: Base64-encoded binary data delimited by colons (`:...:`).
6. **Booleans (`sf-boolean`)**: `?1` for true and `?0` for false.

## 3. Parser Limits and Intentionally Strict Processing

- **Minimum Implementation Limits**: Conformant parsers MUST support Inner Lists with at least **256 members** and Dictionaries with at least **1024 key/value pairs** and keys of at least **64 characters**.
- **Strict Error Handling**: RFC 8941 mandates fail-closed parsing: any syntax error or field-level semantic violation (such as an out-of-range Integer) MUST cause the entire header field to be rejected/ignored rather than partially recovered.
- **Spec-Gen Implications**: When defining new HTTP headers in protocol specs, declaring the field as a Structured Header (`List`, `Dictionary`, or `Item`), enumerating allowed Bare Item types and ranges, and citing RFC 8941 / RFC 9651 eliminates ad-hoc ABNF ambiguity and parser differentials.
  - M. Nottingham, P-H. Kamp, *Structured Field Values for HTTP*, IETF RFC 8941, Proposed Standard, February 2021 (`https://www.rfc-editor.org/info/rfc8941/`, `https://httpwg.org/specs/rfc8941.html`).
