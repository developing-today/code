# Research Supplement: RFC 7951 -- JSON Encoding of Data Modeled with YANG

- **Batch**: `21513-b280` (`Track C`, cells `C370`-`C372`)
- **Primary Source**: IETF RFC 7951, _JSON Encoding of Data Modeled with YANG_, August 2016 (`https://www.rfc-editor.org/info/rfc7951/`)
- **Scope**: Additive, docs-only wire-format reference covering YANG data-node JSON mapping, namespace qualification, 64-bit numeric stringification, `empty` encoding, and I-JSON compliance boundaries.

## 1. Document Structure and Namespace Qualification

Every complete RFC 7951 instance document is a UTF-8 encoded JSON object whose members represent top-level YANG data nodes. Member names within a JSON object are always unique, and object member order is never relied upon.

- **Namespace-qualified names (Section 4)**: A data node identifier is prefixed with its defining YANG module name separated by a colon (`<module-name>:<identifier>`) whenever a node belongs to a different module than its parent (including top-level nodes).
- **`identityref` values (Section 6.8)**: If the referenced identity is defined in a different module than the leaf node containing the `identityref`, the namespace-qualified form MUST be used (e.g., `"iana-if-type:ethernetCsmacd"`); otherwise either the simple or namespace-qualified form is permitted.

## 2. YANG Data-Type to JSON Value Mapping (Section 6)

| YANG Data Type                                        | JSON Representation                           | Normative Rationale                                                                        |
| :---------------------------------------------------- | :-------------------------------------------- | :----------------------------------------------------------------------------------------- |
| `int8`, `int16`, `int32`, `uint8`, `uint16`, `uint32` | JSON number                                   | Fits losslessly within IEEE 754-2008 double-precision integers.                            |
| `int64`, `uint64`, `decimal64`                        | JSON string (lexical form)                    | Prevents IEEE 754 precision loss per I-JSON (RFC 7493) guidance.                           |
| `string`, `enumeration`                               | JSON string                                   | Standard JSON string escaping; `enumeration` uses declared enum names.                     |
| `boolean`                                             | JSON literal `true` / `false`                 | Direct boolean mapping.                                                                    |
| `bits`                                                | JSON string (space-separated bit names)       | Matches YANG XML lexical representation (RFC 7950 Section 9.7).                            |
| `binary`                                              | JSON string (standard Base64)                 | Matches XML compatibility; intentional deviation from I-JSON's `base64url` recommendation. |
| `empty`                                               | Single-element array `[null]`                 | Distinguishes presence of an `empty` leaf from JSON `null` or omission.                    |
| `leaf-list` / `list`                                  | JSON array of scalars / JSON array of objects | Preserves `ordered-by user` semantics when declared in YANG.                               |

## 3. `anydata`, I-JSON Compliance, and Security Boundaries

- **`anydata` nodes (Section 5.5)**: Encoded as a JSON object wrapping arbitrary YANG-modeled subtrees using the same namespace-qualification rules.
- **I-JSON compliance (Section 7)**: RFC 7951 satisfies I-JSON guarantees (UTF-8, unique object member names, order independence, lossless 64-bit numbers), deviating only in using standard Base64 instead of `base64url` for `binary` values.
- **Strict receiver validation (Section 8)**: Receiving software SHOULD reject any JSON payload violating RFC 7951 rules rather than silently coercing malformed types or duplicate keys.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes RFC 7951 encoding rules for schema-driven serialization and parser design without modifying repository code or claiming compiled verification.

- **Primary Source**: IETF RFC 7951, _JSON Encoding of Data Modeled with YANG_, August 2016 (`https://www.rfc-editor.org/info/rfc7951/`)
  | YANG Data Type | JSON Representation | Normative Rationale |
  | :--- | :--- | :--- |
  | `int8`, `int16`, `int32`, `uint8`, `uint16`, `uint32` | JSON number | Fits losslessly within IEEE 754-2008 double-precision integers. |
  | `int64`, `uint64`, `decimal64` | JSON string (lexical form) | Prevents IEEE 754 precision loss per I-JSON (RFC 7493) guidance. |
  | `string`, `enumeration` | JSON string | Standard JSON string escaping; `enumeration` uses declared enum names. |
  | `boolean` | JSON literal `true` / `false` | Direct boolean mapping. |
  | `bits` | JSON string (space-separated bit names) | Matches YANG XML lexical representation (RFC 7950 Section 9.7). |
  | `binary` | JSON string (standard Base64) | Matches XML compatibility; intentional deviation from I-JSON's `base64url` recommendation. |
  | `empty` | Single-element array `[null]` | Distinguishes presence of an `empty` leaf from JSON `null` or omission. |
  | `leaf-list` / `list` | JSON array of scalars / JSON array of objects | Preserves `ordered-by user` semantics when declared in YANG. |
