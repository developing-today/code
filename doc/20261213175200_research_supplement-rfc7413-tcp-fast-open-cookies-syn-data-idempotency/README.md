# Research Supplement: RFC 7413 -- TCP Fast Open (TFO), Cookies & SYN-Data Idempotency

- **Batch**: `21513-b120` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B157`-`B159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes TCP Fast Open (TFO) 0-RTT handshake data delivery, server-issued TFO cookies, and replay/idempotency constraints defined in [RFC 7413: TCP Fast Open](https://www.rfc-editor.org/info/rfc7413) and referenced in [RFC 9623: Implementing Interfaces to Transport Services](https://www.rfc-editor.org/info/rfc9623/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 TFO Cookie Exchange & 0-RTT SYN Data

- **Standard TCP Limitation**: Although standard TCP allows bytes in a `SYN` segment, the receiver cannot deliver that payload to the application until the three-way handshake completes (costing 1 RTT before the server begins processing the request).
- **Cookie Negotiation (First Connection)**: On an initial connection, the client sends a `SYN` with an empty TFO option requesting a cookie. The server generates an opaque TFO cookie (typically encrypting/MACing the client's source IP address with a server-local key) and returns it in the `SYN-ACK`.
- **Subsequent Fast Open**: On subsequent connections, the client includes both the cached TFO cookie and early application data in the `SYN` packet. If the cookie validates, the server immediately accepts the `SYN` data, delivers it to the application, and acknowledges both the `SYN` and the data in `SYN-ACK`. If the cookie is invalid or expired, the server drops the `SYN` data, issues a fresh cookie, and falls back cleanly to a standard three-way handshake.

### 2.2 Mandatory Idempotency & Replay Hazards

- **Duplicate `SYN` Replay Risk**: Because `SYN` packets can be duplicated in the network or replayed by an attacker before the handshake completes, a TFO server can deliver the same `SYN` payload to the application more than once.
- **Application Constraint**: Per RFC 7413 and RFC 9623, applications **MUST NOT** send non-idempotent requests as TFO early data unless an upper-layer protocol (such as TLS 1.3 anti-replay protections or application-level idempotency keys) explicitly tolerates duplicate delivery.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                   | Guardrail                                                                                                    |
| ------------------------------------------------------ | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Duplicate execution of state-mutating RPCs or payments | Sending non-idempotent payloads inside TFO `SYN` early data                  | Restrict TFO `SYN` payloads strictly to safely replayable data (e.g., TLS `ClientHello` or idempotent reads) |
| Server SYN-flood / resource amplification via TFO      | Skipping TFO cookie validation or allowing unbounded pending TFO connections | Validate server-generated IP-bound TFO cookies and enforce `PendingFastOpenRequests` server caps             |
| Blackholed connections behind broken middleboxes       | Retrying `SYN` with TFO option + data indefinitely after no `SYN-ACK`        | Fall back to a plain `SYN` without TFO option/data on timeout and cache negative TFO results per destination |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7413: TCP Fast Open -- RFC Editor](https://www.rfc-editor.org/info/rfc7413)
- [RFC 9623: Implementing Interfaces to Transport Services -- RFC Editor](https://www.rfc-editor.org/info/rfc9623/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Duplicate execution of state-mutating RPCs or payments | Sending non-idempotent payloads inside TFO `SYN` early data | Restrict TFO `SYN` payloads strictly to safely replayable data (e.g., TLS `ClientHello` or idempotent reads) |
  | Server SYN-flood / resource amplification via TFO | Skipping TFO cookie validation or allowing unbounded pending TFO connections | Validate server-generated IP-bound TFO cookies and enforce `PendingFastOpenRequests` server caps |
  | Blackholed connections behind broken middleboxes | Retrying `SYN` with TFO option + data indefinitely after no `SYN-ACK` | Fall back to a plain `SYN` without TFO option/data on timeout and cache negative TFO results per destination |
