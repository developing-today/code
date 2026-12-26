# Research Supplement: RFC 7507 -- `TLS_FALLBACK_SCSV` (`0x56, 0x00`) & `inappropriate_fallback(86)`

- **Batch**: `21513-b144` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B190`-`B192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the protocol-downgrade protection mechanism defined in [RFC 7507: TLS Fallback Signaling Cipher Suite Value (SCSV) for Preventing Protocol Downgrade Attacks](https://datatracker.ietf.org/doc/html/rfc7507) ([RFC Editor info](https://www.rfc-editor.org/info/rfc7507/)) -- specifically the `TLS_FALLBACK_SCSV` sentinel, the fatal `inappropriate_fallback(86)` alert, server/client conformance rules, and its lifecycle status under RFC 8996.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Protocol Values & Alert Allocation

- **`TLS_FALLBACK_SCSV` (`{0x56, 0x00}`)**: A Signaling Cipher Suite Value placed in `ClientHello.cipher_suites`. It does not correspond to a cryptographic cipher suite and can **never** be selected by a server in `ServerHello`; its sole role is a backwards-compatible signal that the client is performing a downgraded fallback retry.
- **`inappropriate_fallback(86)` Alert**: Allocated in the TLS Alert Registry, generated **only by servers**, and **always fatal**.

### 2.2 Server & Client Conformance Rules

- **Server Check (Section 3)**: When `TLS_FALLBACK_SCSV` appears in `ClientHello.cipher_suites` and the highest protocol version **supported (and enabled)** by the server is higher than `ClientHello.client_version`, the server **MUST** abort the handshake with the fatal `inappropriate_fallback(86)` alert. Protocol versions implemented in code but disabled by server operator policy are **not** considered supported (e.g., if TLS 1.2 is disabled, a TLS 1.1 `ClientHello` with `TLS_FALLBACK_SCSV` does not trigger the alert).
- **Client Rules (Section 4)**:
  - When performing a fallback retry with `ClientHello.client_version` lower than the client's highest supported version, the client **SHOULD** include `TLS_FALLBACK_SCSV` in `ClientHello.cipher_suites` (placed after all cipher suites it intends to negotiate).
  - When sending its highest supported protocol version, the client **MUST NOT** include `TLS_FALLBACK_SCSV`.
  - When resuming a session using the protocol version already negotiated for that session, the client **MUST NOT** include `TLS_FALLBACK_SCSV`.
- **Lifecycle Note**: RFC 7507 (April 2015) updated RFCs 2246, 4346, 4347, 5246, and 6347, and was later obsoleted by RFC 8996 (Deprecating TLS 1.0 and TLS 1.1); modern TLS 1.3 deployments rely on built-in `ServerHello.random` downgrade sentinels rather than client fallback retries.

## 3. Architecture & Operational Guardrails

| Hazard                                                                   | Root Cause                                                                                                                                    | Guardrail                                                                                                                                                                     |
| ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Spurious `inappropriate_fallback(86)` failures during session resumption | Client erroneously appends `TLS_FALLBACK_SCSV` on a session-resumption `ClientHello` for a lower-version cached session                       | Omit `TLS_FALLBACK_SCSV` on session-resumption handshakes and whenever offering the client's highest supported version                                                        |
| False alerts behind heterogeneous load-balanced TLS terminators          | One backend enables TLS 1.2 while another disables it, or server code checks compile-time max version instead of operator-enabled max version | Enforce uniform TLS policy across L4 pools and evaluate `TLS_FALLBACK_SCSV` strictly against operator-enabled protocol versions                                               |
| Active MITM downgrade to legacy TLS/SSL                                  | Client performs blind protocol-downgrade retries on transient TCP resets without `TLS_FALLBACK_SCSV`                                          | Disable legacy protocol fallback retries altogether (require TLS 1.2+/1.3 per RFC 8996) and enforce server-side `TLS_FALLBACK_SCSV` verification where TLS 1.2 remains active |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7507: TLS Fallback Signaling Cipher Suite Value (SCSV) -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc7507)
- [RFC 7507 Info & Status -- RFC Editor](https://www.rfc-editor.org/info/rfc7507/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Spurious `inappropriate_fallback(86)` failures during session resumption | Client erroneously appends `TLS_FALLBACK_SCSV` on a session-resumption `ClientHello` for a lower-version cached session | Omit `TLS_FALLBACK_SCSV` on session-resumption handshakes and whenever offering the client's highest supported version |
  | False alerts behind heterogeneous load-balanced TLS terminators | One backend enables TLS 1.2 while another disables it, or server code checks compile-time max version instead of operator-enabled max version | Enforce uniform TLS policy across L4 pools and evaluate `TLS_FALLBACK_SCSV` strictly against operator-enabled protocol versions |
  | Active MITM downgrade to legacy TLS/SSL | Client performs blind protocol-downgrade retries on transient TCP resets without `TLS_FALLBACK_SCSV` | Disable legacy protocol fallback retries altogether (require TLS 1.2+/1.3 per RFC 8996) and enforce server-side `TLS_FALLBACK_SCSV` verification where TLS 1.2 remains active |
