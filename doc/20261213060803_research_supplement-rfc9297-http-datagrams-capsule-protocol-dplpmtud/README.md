# Research Supplement: HTTP Datagrams & the Capsule Protocol (`RFC 9297`)

- **Batch**: `21513-b97` (`code-producer-seat`)
- **Track / Cells**: Track C (`C127`-`C129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9297: HTTP Datagrams and the Capsule Protocol](https://www.rfc-editor.org/info/rfc9297/) (August 2022, D. Schinazi & L. Pardue). RFC 9297 defines a version-independent convention for multiplexing potentially unreliable datagrams inside HTTP connections (underpinning MASQUE UDP/IP proxying and WebTransport) while falling back cleanly to stream-framed Capsules when QUIC `DATAGRAM` frames are unavailable.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Capsule Protocol Negotiation & Framing

- **Scope**: Intended for HTTP extensions (e.g., new HTTP upgrade tokens such as `connect-udp` or `connect-ip`), not general HTTP applications.
- **Activation**: The Capsule Protocol is active only after the server responds with a `2xx` (Successful) or `101` (Switching Protocols) status code. Intermediaries recognize Capsule Protocol usage either via the `Capsule-Protocol` structured header field (Section 3.4) or by understanding the negotiated HTTP Upgrade token. Once active, the request/response data stream carries a sequence of variable-length `(Type, Length, Value)` **Capsules** rather than normal HTTP message content.
- **`DATAGRAM` Capsule (`0x00`, Section 3.5)**: Carries an HTTP Datagram payload over the reliable HTTP data stream (`Type (i) = 0x00, Length (i), HTTP Datagram Payload (..)`), enabling datagram extensions to traverse HTTP/1.1, HTTP/2, or QUIC links without `DATAGRAM` frame support, and allowing reliable bidirectional control capsules even when HTTP/3 Datagrams are active.

### 2.2 Intermediary Re-Encoding & DPLPMTUD Preservation

- **Permitted Re-Encoding**: An intermediary that has identified Capsule Protocol usage on a request stream may translate between QUIC `DATAGRAM` frames and `DATAGRAM` Capsules across hops with differing capabilities.
- **Do Not Silently Upgrade Oversized Datagrams to Capsules**: If an intermediary receives an HTTP Datagram in a QUIC `DATAGRAM` frame and forwards onto a QUIC hop that supports `DATAGRAM` frames, it **SHOULD NOT** convert an oversized datagram (exceeding next-hop PMTU or advertised max UDP payload) into a `DATAGRAM` Capsule -- instead it **SHOULD drop** it. Converting oversized datagrams to stream Capsules hides packet loss and breaks end-to-end **DPLPMTUD** (Datagram Packetization Layer PMTU Discovery).
- **Flow Control & Memory Bounds**: Although `Length` can encode up to `2^62 - 1`, implementations should enforce extension-specific payload limits and discard unusable oversized `DATAGRAM` Capsules without buffering them into memory; intermediaries re-encoding Capsules into QUIC `DATAGRAM` frames should avoid buffering entire capsules in ways that stall stream flow control.

## 3. Architecture & Operational Guardrails

| Hazard                                      | Root Cause                                                                                          | Guardrail                                                                                                           |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Broken end-to-end PMTU discovery (DPLPMTUD) | Proxy falls back to `DATAGRAM` Capsules whenever a QUIC `DATAGRAM` exceeds next-hop PMTU            | Drop oversized QUIC `DATAGRAM` frames on datagram-capable hops rather than silently wrapping them in Capsules       |
| Proxy memory exhaustion / OOM               | Buffering arbitrarily large `DATAGRAM` Capsules (varint length up to `2^62 - 1`) before validation  | Enforce strict per-extension maximum datagram payload sizes and discard oversized capsules without buffering        |
| Accidental re-encoding of opaque streams    | Intermediary translates capsules without verifying `Capsule-Protocol` header or known upgrade token | Re-encode between QUIC `DATAGRAM` frames and `DATAGRAM` Capsules only after confirming Capsule Protocol negotiation |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9297: HTTP Datagrams and the Capsule Protocol -- RFC Editor](https://www.rfc-editor.org/info/rfc9297/)
- [RFCs about MASQUE -- RFC Editor](https://www.rfc-editor.org/subjects/masque/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Broken end-to-end PMTU discovery (DPLPMTUD) | Proxy falls back to `DATAGRAM` Capsules whenever a QUIC `DATAGRAM` exceeds next-hop PMTU | Drop oversized QUIC `DATAGRAM` frames on datagram-capable hops rather than silently wrapping them in Capsules |
  | Proxy memory exhaustion / OOM | Buffering arbitrarily large `DATAGRAM` Capsules (varint length up to `2^62 - 1`) before validation | Enforce strict per-extension maximum datagram payload sizes and discard oversized capsules without buffering |
  | Accidental re-encoding of opaque streams | Intermediary translates capsules without verifying `Capsule-Protocol` header or known upgrade token | Re-encode between QUIC `DATAGRAM` frames and `DATAGRAM` Capsules only after confirming Capsule Protocol negotiation |
