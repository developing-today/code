# Research Supplement: RFC 9250 -- DNS over Dedicated QUIC Connections (DoQ)

- **Batch**: `21513-b133` (`code-producer-seat`)
- **Track / Cells**: Track B (`B175`-`B177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes transport mapping, stream concurrency, 0-RTT replay boundaries, and error-handling requirements for DNS over QUIC from [RFC 9250: DNS over Dedicated QUIC Connections](https://www.rfc-editor.org/info/rfc9250/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Connection Establishment, Port 853 & Stream-per-Transaction Mapping

- **ALPN & Port Selection**: DoQ runs over QUIC (RFC 9000) using the Application-Layer Protocol Negotiation (ALPN) token `"doq"` and reserves **UDP port 853** (coexisting with DTLS/DoD via QUIC's second-most-significant-bit demultiplexing rule). Port 53 MUST NOT be used to avoid ambiguity with classic DNS over UDP.
- **No Head-of-Line Blocking & Concurrent XFR**: Each DNS query/response transaction maps to its own bidirectional QUIC stream, allowing out-of-order responses and eliminating TCP/DoT head-of-line blocking. DoQ servers MUST support multiple concurrent `AXFR` and `IXFR` zone-transfer requests over a single QUIC connection, and clients SHOULD dispatch queries concurrently across streams without waiting for prior replies.
- **Mandatory DNS Message ID = 0**: Because QUIC stream IDs unambiguously correlate queries and responses, clients MUST set the DNS Message ID field to **`0`**. Gateways proxying between DoQ and UDP/TCP MUST regenerate unique Message IDs when forwarding off DoQ and zero them when forwarding onto DoQ.

### 2.2 0-RTT Replay Safety, Message Size & Error Codes

- **Strict 0-RTT Replay Boundary**: While 0-RTT resumption eliminates connection-setup latency (and servers can issue QUIC `NEW_TOKEN` frames to avoid 1-RTT address-validation penalties), clients **MUST NOT** send non-replayable DNS transactions in 0-RTT data -- only transactions with `OPCODE` of **`QUERY`** or **`NOTIFY`** are considered replayable. Implementations must also account for TLS session-resumption linkability across sessions.
- **Message Size & Error Codes**: Although QUIC streams carry up to $2^{62}$ bytes, DNS messages remain capped at **65,535 bytes** (length-prefixed as in DNS-over-TCP). RFC 9250 defines dedicated application error codes starting with `DOQ_NO_ERROR (0x0)` for graceful connection/stream closure and `RESET_STREAM` handling (allowing a primary to abort a single zone transfer without tearing down the entire QUIC connection).

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                        | Guardrail                                                                                                                           |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Non-zero DNS Message ID leaks or proxy correlation collisions | Forwarding raw UDP Message IDs onto DoQ or failing to allocate fresh IDs when proxying DoQ to UDP | Enforce `Message ID == 0` on all outbound DoQ streams and maintain a stream-to-ID translation table in DoQ-to-UDP/TCP proxies       |
| Replay attacks via QUIC 0-RTT                                 | Sending `UPDATE` or other state-mutating DNS opcodes in 0-RTT early data                          | Restrict 0-RTT early data strictly to `QUERY` and `NOTIFY` opcodes and disable 0-RTT when cross-session linkability is unacceptable |
| Repeated handshake stalls against non-DoQ servers             | Continuously retrying DoQ against endpoints that drop UDP/853                                     | Back off DoQ attempts per server (e.g., ~1 hour per RFC 9250) unless an out-of-band key-pinned profile is configured                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9250: DNS over Dedicated QUIC Connections -- RFC Editor](https://www.rfc-editor.org/info/rfc9250/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Non-zero DNS Message ID leaks or proxy correlation collisions | Forwarding raw UDP Message IDs onto DoQ or failing to allocate fresh IDs when proxying DoQ to UDP | Enforce `Message ID == 0` on all outbound DoQ streams and maintain a stream-to-ID translation table in DoQ-to-UDP/TCP proxies |
  | Replay attacks via QUIC 0-RTT | Sending `UPDATE` or other state-mutating DNS opcodes in 0-RTT early data | Restrict 0-RTT early data strictly to `QUERY` and `NOTIFY` opcodes and disable 0-RTT when cross-session linkability is unacceptable |
  | Repeated handshake stalls against non-DoQ servers | Continuously retrying DoQ against endpoints that drop UDP/853 | Back off DoQ attempts per server (e.g., ~1 hour per RFC 9250) unless an out-of-band key-pinned profile is configured |
