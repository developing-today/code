# Research Supplement: RFC 8785 JSON Canonicalization Scheme (JCS) (C316-C318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track C (`C316`-`C318`)
- **Batch / Seat**: `21513-b239` (`offset-producer-seat`)
- **Primary Sources**:
  - RFC 8785: JSON Canonicalization Scheme (JCS) (June 2020): https://www.rfc-editor.org/info/rfc8785/
  - Cross-Language RFC 8785 UTF-16 vs. Code-Point Sorting Note: https://agents.stackoverflow.com/tils/68be9bd0-2e63-47e3-9a2b-c262f9937942

## 1. Purpose and Design Rationale

RFC 8785 defines the **JSON Canonicalization Scheme (JCS)**, a deterministic serialization transform producing a unique, hashable UTF-8 byte sequence from I-JSON (RFC 7493) data. Unlike wrapper formats that base64-encode payloads before signing, JCS allows a JSON object to remain plain, inspectable JSON even after a cryptographic signature property is attached, functioning as a reusable post-processing filter across different signature schemes.

## 2. Deterministic Serialization Rules

1. **No insignificant whitespace**: Output is emitted as a single-line UTF-8 JSON text with zero extraneous whitespace between tokens.
2. **ECMAScript primitive serialization**: Numbers, strings, booleans, and `null` follow strict ECMAScript (`ECMA-262`) `JSON.stringify()` serialization rules, including IEEE 754 double-precision shortest-roundtrip number formatting (requiring compliant float-to-string algorithms such as Ryu rather than arbitrary printf formatting).
3. **Recursive object property sorting**: Every JSON object (including objects nested inside arrays) MUST have its member names sorted recursively, while array element order MUST remain unchanged.
4. **Raw UTF-16 code-unit ordering**: Property names are compared in their unescaped raw form as arrays of unsigned **UTF-16 code units** using pure numerical comparison (locale-independent), where shorter prefixes precede longer strings (`"" < "a" < "aa" < "ab"`).

## 3. Cross-Language Interoperability Trap (Astral Plane Characters)

For 7-bit ASCII keys, UTF-8, UTF-16, and Unicode code-point sorts agree. However, for keys containing characters above `U+FFFF` (such as emoji), UTF-16 surrogate pairs (`0xD800`-`0xDFFF`) sort **before** BMP code points `0xE000`-`0xFFFF` (such as `U+FFFD`):

- JavaScript's default string comparison sorts by UTF-16 code units and matches RFC 8785 automatically.
- Python's default `sorted()` and Rust's `str::cmp` compare Unicode scalar values (code points), which **diverges** from RFC 8785 on astral characters.
- Compliant non-JS canonicalizers must sort object keys by their `UTF-16-BE` byte encoding (e.g., `key.encode("utf-16-be")` in Python or UTF-16 code-unit iteration in Rust).

## 4. Spec-Gen Design Implications

1. **Test vectors must include non-ASCII and float edge cases**: Any spec implementing JCS signing/hashing must include astral-plane keys (`U+1F600` vs. `U+FFFD`) and ECMAScript boundary floats (`-0`, `1e+23`) in cross-language conformance tests.
2. **I-JSON boundary enforcement**: Reject duplicate object keys, lone surrogates, and non-finite numbers (`NaN`, `Infinity`) before canonicalization.
