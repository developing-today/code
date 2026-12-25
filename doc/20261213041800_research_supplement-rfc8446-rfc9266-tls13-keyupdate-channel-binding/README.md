# Research Supplement: TLS 1.3 `KeyUpdate` (RFC 8446) & `tls-exporter` Channel Bindings (RFC 9266)

- **Batch**: `21513-b93` (`code-producer-seat`)
- **Track / Cells**: Track B (`B121`-`B123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes TLS 1.3 post-handshake traffic key rotation from [RFC 8446: The Transport Layer Security (TLS) Protocol Version 1.3](http://pike.lysator.liu.se/rfc8446.xml) and TLS 1.3 channel bindings from [RFC 9266: Channel Bindings for TLS 1.3](https://www.rfc-editor.org/info/rfc9266/) (July 2022). It documents the `KeyUpdate` state machine, why `tls-unique` (RFC 5929) is unsuitable without unique session transcripts, and how `tls-exporter` derives 32-byte Exported Keying Material (EKM) for SCRAM, GSS-API, and RPC-with-TLS.

## 2. Primary Specification & Grounded Mechanics

### 2.1 RFC 8446 `KeyUpdate` Post-Handshake Rekeying

TLS 1.3 replaces TLS 1.2 renegotiation with lightweight `KeyUpdate` handshake messages carrying a single enum field `request_update`:

- **`update_not_requested (0)`**: Sender rotates its own sending traffic keys; recipient updates its receiving keys and does **not** need to send a `KeyUpdate` in reply.
- **`update_requested (1)`**: Sender rotates its sending traffic keys and requests peer rotation; the recipient **MUST** send its own `KeyUpdate` with `request_update = update_not_requested (0)` prior to sending its next Application Data record (preventing infinite ping-pong loops).
- **Invalid Enum Values**: If an implementation receives any value other than `0` or `1`, it **MUST** terminate the connection with an `illegal_parameter` alert.

### 2.2 RFC 8446 Keying Material Exporters & RFC 9266 `tls-exporter`

RFC 8446 Section 7.5 computes TLS exporter values as:

`TLS-Exporter(label, context_value, key_length) = HKDF-Expand-Label(Derive-Secret(exporter_key, label, ""), "exporter", Hash(context_value), key_length)`

Implementations **MUST** use `exporter_master_secret` unless an application explicitly specifies `early_exporter_master_secret` for 0-RTT contexts.

RFC 9266 fills the TLS 1.3 channel-binding gap left in RFC 8446 Appendix C.5 by defining the **`tls-exporter`** channel binding type (updating RFC 5929, RFC 5801, RFC 5802, and RFC 7677):

- **Exact EKM Inputs**:
  - **Label**: ASCII string `"EXPORTER-Channel-Binding"` (with no terminating NUL byte).
  - **Context value**: Zero-length string (`""`).
  - **Length**: `32` bytes.
- **Uniqueness Requirement**: `tls-exporter` is only defined when the TLS handshake yields unique master keys -- always true for TLS 1.3, and true for legacy TLS (< 1.3) only when the Extended Master Secret extension (RFC 7627) is negotiated (mitigating the triple-handshake attack that affected `tls-unique`).

## 3. Protocol & Security Guardrails

| Hazard                                           | Root Cause                                                              | Guardrail                                                                                |
| ------------------------------------------------ | ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Infinite `KeyUpdate` loop between peers          | Responder replies to `update_requested` with another `update_requested` | Always set `request_update = update_not_requested` in reply `KeyUpdate` messages         |
| Accepting unknown `KeyUpdateRequest` byte values | Non-strict enum decoding                                                | Terminate immediately with TLS `illegal_parameter` alert for values outside `{0, 1}`     |
| Using `tls-unique` on TLS 1.3 connections        | Legacy SASL/SCRAM configuration predating RFC 9266                      | Negotiate `tls-exporter` (32-byte EKM with `"EXPORTER-Channel-Binding"`) for TLS 1.3+    |
| Weak channel binding on TLS 1.2 fallback         | Negotiating `tls-exporter` without RFC 7627 Extended Master Secret      | Enforce TLS 1.3 (or require RFC 7627 EMS on TLS 1.2) whenever channel binding is enabled |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9266: Channel Bindings for TLS 1.3](https://www.rfc-editor.org/info/rfc9266/)
- [RFC 8446: The Transport Layer Security (TLS) Protocol Version 1.3](http://pike.lysator.liu.se/rfc8446.xml)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Infinite `KeyUpdate` loop between peers | Responder replies to `update_requested` with another `update_requested` | Always set `request_update = update_not_requested` in reply `KeyUpdate` messages |
  | Accepting unknown `KeyUpdateRequest` byte values | Non-strict enum decoding | Terminate immediately with TLS `illegal_parameter` alert for values outside `{0, 1}` |
  | Using `tls-unique` on TLS 1.3 connections | Legacy SASL/SCRAM configuration predating RFC 9266 | Negotiate `tls-exporter` (32-byte EKM with `"EXPORTER-Channel-Binding"`) for TLS 1.3+ |
  | Weak channel binding on TLS 1.2 fallback | Negotiating `tls-exporter` without RFC 7627 Extended Master Secret | Enforce TLS 1.3 (or require RFC 7627 EMS on TLS 1.2) whenever channel binding is enabled |
