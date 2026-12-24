# RFC 8259 (STD 90): JSON UTF-8 Mandate, Duplicate Member Hazards, and IEEE-754 Number Interoperability

- **Batch**: `21513-b210` (Track C, items `C277`-`C279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [IETF RFC 8259 / STD 90 -- The JavaScript Object Notation (JSON) Data Interchange Format](https://www.ietf.org/ietf-ftp/rfc/std/std90.txt)

## 1. Grammar Scope and UTF-8 Mandate (`C277`)

RFC 8259 (STD 90, obsoleting RFC 7159 and RFC 4627) defines JSON as a minimal portable grammar comprising six structural characters, strings, base-10 numbers, and three lowercase literal names (`false`, `null`, `true`).

- **Top-level values**: Any JSON value (not only an object or array) is a valid JSON text under RFC 8259, though some legacy parsers still expect a top-level object or array.
- **Mandatory UTF-8**: JSON text exchanged between systems outside a closed ecosystem **MUST** be encoded in UTF-8 (a stricter requirement than earlier JSON RFCs).
- **Disallowed numeric forms**: Leading zeros on integers, `NaN`, and `Infinity` are excluded from the JSON number grammar.

## 2. Duplicate Object Names and Member Ordering (`C278`)

RFC 8259 states that object member names **SHOULD** be unique and that member ordering is not semantically significant, but does not mandate how parsers react to duplicates:

- Different parsers silently keep the first key, keep the last key, or reject the payload -- creating severe differential-parsing hazards when a JSON document crosses a validation-to-execution trust boundary (including duplicate keys disguised via `\uXXXX` escape sequences).
- Interoperable generators must emit unique member names, and security-sensitive or strict parsers should reject duplicate member names outright and perform code-unit-exact string comparison.

## 3. Number Precision and Parser Limits (`C279`)

While the JSON grammar places no syntactic bound on numeric magnitude or precision, widely deployed implementations (including JavaScript) represent numbers as IEEE-754 `binary64` floats:

- **Safe integer range**: Only integers within `[-(2^53) + 1, (2^53) - 1]` are guaranteed to round-trip with exact agreement across IEEE-754 `binary64` implementations. Larger 64-bit identifiers or decimal monetary amounts should be serialized as strings.
- **Permitted implementation limits**: RFC 8259 Section 9 explicitly permits parsers to enforce limits on total text size, maximum nesting depth, numeric range/precision, and string length/contents.

## 4. Interoperability Audit Checklist

- Reject duplicate object keys (post-unescape) and invalid UTF-8 / unpaired surrogates at API ingress boundaries.
- Encode 64-bit integer IDs and high-precision decimals as JSON strings when payloads may traverse IEEE-754 `binary64` consumers.
