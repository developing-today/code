# Research Supplement: RFC 7493 -- The `I-JSON` Message Format (UTF-8, IEEE 754 Precision & Object Constraints)

- **Batch**: `21513-b124` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C163`-`C165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the strict interoperability profile of JSON ("I-JSON") from [RFC 7493: The I-JSON Message Format](https://www.rfc-editor.org/info/rfc7493/), which is referenced by downstream specifications such as [RFC 8949 (CBOR)](https://www.rfc-editor.org/info/rfc8949/) and [RFC 9535 (JSONPath)](https://www.rfc-editor.org/info/rfc9535/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Mandatory UTF-8 & Surrogate/Noncharacter Prohibition (Section 2.1)

- **Strict UTF-8**: Every I-JSON message MUST be encoded in UTF-8 (`RFC 3629`).
- **No Unpaired Surrogates or Noncharacters**: Object member names and string values MUST NOT contain Unicode Surrogate code points or Noncharacters -- whether encoded directly in UTF-8 or via `\uXXXX` escapes. For example, `"\uDEAD"` is invalid because it is an unpaired surrogate, whereas a properly paired surrogate escape sequence such as `"\uD800\uDEAD"` represents a valid scalar value and is legal.

### 2.2 IEEE 754 `binary64` Numeric Limits & Object Constraints (Sections 2.2-2.3)

- **Safe Integer Bounds**: Because widely deployed parsers (notably JavaScript/ECMAScript) represent JSON numbers as IEEE 754-2008 `binary64` (double-precision floating point), I-JSON senders MUST NOT assume receivers preserve exact integers outside `[-(2^53)+1, (2^53)-1]` (i.e., absolute value `<= 9007199254740991`) or arbitrary-precision floats like `1E400`.
- **String-Encoded 64-Bit IDs & High-Precision Decimals**: RFC 7493 explicitly RECOMMENDS encoding 64-bit integers, snowflake IDs, or exact decimal amounts as **JSON strings** whenever exact cross-language interchange is required.
- **Unique Object Keys & Top-Level Constructs**: I-JSON objects MUST NOT contain duplicate member names (eliminating parser-dependent first-wins vs last-wins divergence), and protocol designers should prefer top-level JSON objects or arrays for maximum compatibility with older parsers.

## 3. Architecture & Operational Guardrails

| Hazard                                                                            | Root Cause                                                               | Guardrail                                                                                   |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- |
| Silent ID corruption in web/JS clients (`9007199254740993` -> `9007199254740992`) | Serializing 64-bit database IDs or nanosecond timestamps as JSON numbers | Encode 64-bit integers and exact monetary decimals as JSON strings per RFC 7493 Section 2.2 |
| Security policy bypass via duplicate JSON keys                                    | Different microservices picking first vs last duplicate key in a payload | Enforce strict duplicate-key rejection in API gateways and schema validators                |
| Deserialization panics in strict UTF-8 languages (e.g., Rust `serde_json`)        | Upstream emitters producing lone `\uD800`-`\uDFFF` surrogate escapes     | Validate and reject unpaired surrogates and Unicode noncharacters at ingress                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7493: The I-JSON Message Format -- RFC Editor](https://www.rfc-editor.org/info/rfc7493/)
- [RFC 8949: Concise Binary Object Representation (CBOR) -- RFC Editor](https://www.rfc-editor.org/info/rfc8949/)
- [RFC 9535: JSONPath: Query Expressions for JSON -- RFC Editor](https://www.rfc-editor.org/info/rfc9535/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Security policy bypass via duplicate JSON keys | Different microservices picking first vs last duplicate key in a payload | Enforce strict duplicate-key rejection in API gateways and schema validators |
  | Deserialization panics in strict UTF-8 languages (e.g., Rust `serde_json`) | Upstream emitters producing lone `\uD800`-`\uDFFF` surrogate escapes | Validate and reject unpaired surrogates and Unicode noncharacters at ingress |
