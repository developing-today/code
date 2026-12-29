# Research Supplement: RFC 8785 -- JSON Canonicalization Scheme (JCS)

- **Batch**: `21513-b134` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E175`-`E177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes deterministic JSON serialization for cryptographic hashing and signing from [RFC 8785: JSON Canonicalization Scheme (JCS)](https://www.rfc-editor.org/info/rfc8785/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 I-JSON Subset & Deterministic Primitive Serialization

- **Signing JSON Without Opaque Wrapping**: RFC 8785 defines a deterministic UTF-8 serialization of JSON constrained to the **I-JSON (RFC 7493)** subset, allowing a JSON document to remain readable JSON after signing (e.g., removing a designated signature property, canonicalizing, and verifying) instead of wrapping payloads in base64url blobs.
- **ECMAScript Number & String Rules**: Numbers MUST follow **ECMAScript (`ECMA-262`) `Number::toString`** serialization (finite IEEE 754 doubles only; `NaN`/`Infinity` are hard errors; plain notation for $10^{-6} \le |x| < 10^{21}$ and exponential outside; no trailing `.0`). Strings use minimal JSON escaping (mandatory escapes plus lowercase `\uXXXX` for control characters). Per Section 3.2.2.2, **lone surrogates** (e.g., `U+DEAD`) MUST cause a compliant implementation to fail with an error rather than silently substituting `U+FFFD`.

### 2.2 Recursive UTF-16 Code-Unit Property Sorting

- **UTF-16 Order vs. UTF-8 Byte Order**: Object properties MUST be sorted recursively (including objects nested inside arrays, while preserving array element order). Sorting operates on raw (unescaped) property names encoded as **UTF-16 code units** compared as unsigned integers, independent of locale.
- **Supplementary Plane Divergence**: Standard UTF-8 byte-order sorting (e.g., Rust `BTreeMap<String, _>` or C++ `std::map<std::string, _>`) matches UTF-16 order only for BMP characters (`U+0000`-`U+FFFF`); for supplementary characters (`>= U+10000`), UTF-16 surrogate pairs (`0xD800`-`0xDFFF`) sort **before** BMP characters in `U+E000`-`U+FFFF`, whereas UTF-8 sorts by Unicode scalar value. Compliant JCS encoders must therefore sort keys with an explicit UTF-16 code-unit comparator.

## 3. Architecture & Operational Guardrails

| Hazard                                                                 | Root Cause                                                                              | Guardrail                                                                                                                                             |
| ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Signature verification mismatch on emoji or supplementary Unicode keys | Sorting object keys by UTF-8 bytes (`BTreeMap<String, _>`) instead of UTF-16 code units | Implement an explicit UTF-16 code-unit comparator for JCS key sorting and test with supplementary-plane (`>= U+10000`) plus `U+E000`-`U+FFFF` vectors |
| Cross-language hash drift on floating-point or large integer fields    | Divergent float formatters or silent precision loss above $2^{53}-1$                    | Use an RFC 8785-verified ECMAScript dtoa formatter, reject `NaN`/`Infinity` and duplicate keys, and encode 64-bit integers/timestamps as strings      |
| Silent corruption of invalid Unicode inputs                            | Using lossy UTF-8 decoding (`U+FFFD` replacement) on lone surrogates                    | Reject lone surrogates and invalid UTF-8 with a hard error per RFC 8785 Section 3.2.2.2                                                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8785: JSON Canonicalization Scheme (JCS) -- RFC Editor](https://www.rfc-editor.org/info/rfc8785/)
