# Research Supplement: `RFC 7515` JWS & `RFC 7797` Unencoded / Detached Payloads (`b64` & `crit`)

- **Batch**: `21513-b111` (`code-producer-seat`)
- **Track / Cells**: Track E (`E145`-`E147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the JSON Web Signature (JWS) Unencoded Payload Option (`b64: false`), mandatory `crit` enforcement, and detached payload handling from [RFC 7797: JSON Web Signature (JWS) Unencoded Payload Option](https://www.rfc-editor.org/info/rfc7797/) (February 2016, M. Jones, extending RFC 7515) and the [Authlib `joserfc` RFC 7797 Reference](https://jose.authlib.org/en/rfc/7797/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Unencoded Payload Signing Input (`b64: false`)

Standard RFC 7515 JWS signs `BASE64URL(protected) || '.' || BASE64URL(payload)`. RFC 7797 introduces the boolean `b64` header parameter (default `true`):

- When `"b64": false`, the JWS Signing Input becomes `BASE64URL(protected) || '.' || payload` (signing the raw, unencoded payload bytes directly).
- This avoids the ~33% Base64URL expansion overhead for large streaming payloads or **detached payloads** (RFC 7515 Appendix F) where the payload is transmitted out-of-band (e.g., an HTTP body signed by a detached JWS header).

### 2.2 Mandatory `crit` Protection Against Misinterpretation

- **Load-Bearing Security Requirement (RFC 7797 Section 6)**: Whenever the `b64` header parameter is present, the JWS Protected Header **MUST** include `"crit": ["b64"]` (or include `"b64"` in the `crit` array).
- This forces any RFC 7515 verifier that does not implement RFC 7797 to **reject** the JWS rather than silently misinterpreting raw bytes as Base64URL-encoded input.
- Verifiers MUST enforce that `"b64"` appears in `"crit"` before performing signature verification.

### 2.3 Attached Payload Character Constraints & Profile Consistency

- **Compact Serialization (Attached, `b64: false`)**: Non-detached payloads cannot contain `.` (`0x2E`) and must stick to allowed ASCII octets (`%x20-2D` and `%x2F-7E`) if transmitted without modification.
- **JSON Serialization (Attached, `b64: false`)**: Unencoded non-detached payloads must be valid UTF-8 sequences representable as JSON strings (after JSON string unescaping).
- **Fixed Application Profile**: RFC 7797 Section 7 recommends that application profiles fix whether `b64: false` is used in a given context rather than dynamically toggling `b64` per message.

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                             | Guardrail                                                                                                                                          |
| ----------------------------------------------- | -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Signing-input confusion by legacy JWS verifiers | Emitting `"b64": false` without listing `"b64"` in `"crit"`                            | Require `"b64"` in `"crit"` on both producer and verifier; reject tokens with `"b64": false` missing from `"crit"` before signature checks         |
| Delimiter collision in Compact Serialization    | Attaching an unencoded payload containing `.` (`0x2E`) in Compact Serialization        | Use detached payloads (omitting the middle segment: `<protected>..<signature>`) or JSON Serialization for arbitrary binary/dot-containing payloads |
| Dynamic `b64` ambiguity across endpoints        | Allowing the same endpoint to accept both `b64: true` and `b64: false` interchangeably | Pin `b64` mode per application profile / endpoint contract                                                                                         |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7797: JSON Web Signature (JWS) Unencoded Payload Option -- RFC Editor](https://www.rfc-editor.org/info/rfc7797/)
- [RFC 7797 Reference -- joserfc / Authlib](https://jose.authlib.org/en/rfc/7797/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Signing-input confusion by legacy JWS verifiers | Emitting `"b64": false` without listing `"b64"` in `"crit"` | Require `"b64"` in `"crit"` on both producer and verifier; reject tokens with `"b64": false` missing from `"crit"` before signature checks |
  | Delimiter collision in Compact Serialization | Attaching an unencoded payload containing `.` (`0x2E`) in Compact Serialization | Use detached payloads (omitting the middle segment: `<protected>..<signature>`) or JSON Serialization for arbitrary binary/dot-containing payloads |
  | Dynamic `b64` ambiguity across endpoints | Allowing the same endpoint to accept both `b64: true` and `b64: false` interchangeably | Pin `b64` mode per application profile / endpoint contract |
