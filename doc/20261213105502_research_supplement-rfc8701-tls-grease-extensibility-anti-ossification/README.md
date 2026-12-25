# Research Supplement: TLS GREASE & Extensibility Anti-Ossification (`RFC 8701`)

- **Batch**: `21513-b106` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B139`-`B141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the TLS GREASE (Generate Random Extensions And Sustain Extensibility) mechanism and peer compliance rules from [RFC 8701: Applying Generate Random Extensions And Sustain Extensibility (GREASE) to TLS Extensibility](https://www.rfc-editor.org/info/rfc8701/) (January 2020) and [JA4 Fingerprinting & GREASE Handling](https://www.thumbmarkjs.com/content/ja4-fingerprint/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Purpose & Sparse Reserved Value Pattern

TLS relies on clients advertising supported parameters (cipher suites, extensions, named groups, versions, signature algorithms) and servers selecting from them while ignoring unknown values. In practice, broken servers and middleboxes ossify on fixed lists and fail handshakes when new code points appear.

- **GREASE Code Points**: RFC 8701 reserves 16 sparse 16-bit values following the pattern **`0x?a?a`** (`0x0a0a`, `0x1a1a`, `0x2a2a`, ..., `0xfafa` -- where both bytes are identical and have low nibble `0x0a`).
- **Sparse Allocation**: Values are intentionally spaced across the code-point range to discourage broken implementations from special-casing a contiguous range rather than properly ignoring unknown values.

### 2.2 Mandatory Client & Server Behavior (Sections 3 & 4)

- **Never Negotiate GREASE**: Servers MUST NOT negotiate any GREASE value offered in a `ClientHello`, and clients MUST NOT negotiate any GREASE value offered by a server. Both peers MUST ignore unknown values and negotiate from remaining valid parameters.
- **TLS 1.3 `CertificateRequest` Greasing (Section 4.1)**: Servers MAY advertise GREASE extension values and GREASE signature algorithms in `signature_algorithms` / `signature_algorithms_cert` inside TLS 1.3 `CertificateRequest`.
- **Hard Rejection of Negotiated GREASE**: Servers MUST fail the connection if a GREASE value appears in any TLS 1.3 `Certificate` extension or as the signature algorithm in a client `CertificateVerify` signature; clients similarly fail the connection if a server selects a GREASE value.
- **Randomization & Privacy**: Implementations SHOULD choose GREASE values randomly per connection; deterministic GREASE selection can create a privacy-degrading fingerprint of the implementation or individual user.

### 2.3 Impact on TLS Fingerprinting (`JA3` / `JA4`)

Because browsers insert a random GREASE value (1 of 16) on every connection, naive fingerprinting splits a single browser into 16 distinct hashes. Standards such as **JA4** explicitly strip all GREASE values (`(v & 0x0f0f) == 0x0a0a and (v >> 8) == (v & 0xff)`) before hashing cipher suites, extensions, and signature algorithms.

## 3. Architecture & Operational Guardrails

| Hazard                                                       | Root Cause                                                                                        | Guardrail                                                                                                     |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| TLS server or firewall rejects modern clients                | Implementation aborts on unrecognized `ClientHello` cipher/extension IDs instead of ignoring them | Ensure TLS stacks and L7 inspection proxies strictly ignore unknown advertised values per RFC 8446 / RFC 8701 |
| Security telemetry explodes into 16x fingerprint cardinality | JA3/JA4 parser fails to filter `0x?a?a` GREASE values in extensions or signature algorithms       | Strip all 16 RFC 8701 GREASE code points before computing TLS fingerprints                                    |
| Client leaks static identity across connections              | Hardcoding a single fixed GREASE value instead of randomizing per handshake                       | Select GREASE code points uniformly at random per handshake per RFC 8701 Section 5                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8701: Applying Generate Random Extensions And Sustain Extensibility (GREASE) to TLS Extensibility -- RFC Editor](https://www.rfc-editor.org/info/rfc8701/)
- [JA4 Fingerprinting and GREASE Handling -- ThumbmarkJS](https://www.thumbmarkjs.com/content/ja4-fingerprint/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | TLS server or firewall rejects modern clients | Implementation aborts on unrecognized `ClientHello` cipher/extension IDs instead of ignoring them | Ensure TLS stacks and L7 inspection proxies strictly ignore unknown advertised values per RFC 8446 / RFC 8701 |
  | Security telemetry explodes into 16x fingerprint cardinality | JA3/JA4 parser fails to filter `0x?a?a` GREASE values in extensions or signature algorithms | Strip all 16 RFC 8701 GREASE code points before computing TLS fingerprints |
  | Client leaks static identity across connections | Hardcoding a single fixed GREASE value instead of randomizing per handshake | Select GREASE code points uniformly at random per handshake per RFC 8701 Section 5 |
