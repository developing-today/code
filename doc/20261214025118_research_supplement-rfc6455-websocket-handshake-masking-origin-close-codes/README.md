# Research Supplement: RFC 6455 -- The WebSocket Protocol (Handshake, Masking & Security)

- **Batch**: `21513-b138` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E181`-`E183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the HTTP/1.1 opening handshake, asymmetric client-to-server frame masking rules, control-frame semantics, and cross-site WebSocket hijacking (`Origin`) defenses from [RFC 6455: The WebSocket Protocol](https://www.rfc-editor.org/info/rfc6455/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Opening Handshake & `Sec-WebSocket-Accept`

- **HTTP/1.1 Upgrade**: A WebSocket connection begins with an HTTP/1.1 `Upgrade: websocket` / `Connection: Upgrade` request (version `13`) carrying a client-generated `Sec-WebSocket-Key`.
- **Deterministic Handshake Proof**: The server responds with `101 Switching Protocols` and `Sec-WebSocket-Accept` computed as `Base64(SHA-1(Sec-WebSocket-Key || "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"))` (concatenating the raw header string, not base64-decoded). This proves protocol understanding to intermediaries -- **it is NOT authentication**.

### 2.2 Asymmetric Client Masking & Control Frames

- **Mandatory Client-to-Server Masking**: Every frame sent from client to server MUST be masked with a fresh random 32-bit masking key, **whether or not the connection runs over TLS (`wss://`)**, to prevent script-controlled bytes from poisoning intermediary caches/proxies with forged HTTP requests.
- **Strict Protocol Error Enforcement (`1002`)**: A server **MUST close the connection** upon receiving an unmasked client frame (and MAY send a Close frame with status code **`1002`**, protocol error). Conversely, a server **MUST NOT mask** any frame it sends to the client, and a client **MUST close the connection** if it detects a masked server frame (likewise optionally with status code `1002`).
- **Control Frames**: Opcodes `0x8` (Close), `0x9` (Ping), and `0xA` (Pong) manage connection liveness and orderly shutdown (a peer answers Ping with Pong echoing the same payload and echoes a Close frame before closing the socket).
- **Origin & Session Auth Boundaries**: RFC 6455 does not enforce Same-Origin Policy or per-message re-authentication. A server that fails to validate the `Origin` header accepts browser connections from any site (enabling Cross-Site WebSocket Hijacking when cookie authentication is used).

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                                        | Guardrail                                                                                                     |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Cross-Site WebSocket Hijacking (CSWSH)            | Authenticating WebSocket handshakes with ambient cookies without checking the `Origin` header     | Strictly allowlist `Origin` on the HTTP upgrade request and bind sockets to revocable sessions                |
| Unbounded memory exhaustion from oversized frames | Accepting arbitrary declared frame lengths (up to `2^63` bytes) or unbounded fragmented messages  | Enforce explicit per-frame and per-message size caps and close violating peers with status code `1009`        |
| Masking-bit protocol violations                   | Skipping client mask validation on TLS-terminated listeners or accidentally masking server frames | Enforce RFC 6455 Section 5.1 masking invariants on both `ws://` and `wss://`, closing on mismatch with `1002` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6455: The WebSocket Protocol -- RFC Editor](https://www.rfc-editor.org/info/rfc6455/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cross-Site WebSocket Hijacking (CSWSH) | Authenticating WebSocket handshakes with ambient cookies without checking the `Origin` header | Strictly allowlist `Origin` on the HTTP upgrade request and bind sockets to revocable sessions |
  | Unbounded memory exhaustion from oversized frames | Accepting arbitrary declared frame lengths (up to `2^63` bytes) or unbounded fragmented messages | Enforce explicit per-frame and per-message size caps and close violating peers with status code `1009` |
  | Masking-bit protocol violations | Skipping client mask validation on TLS-terminated listeners or accidentally masking server frames | Enforce RFC 6455 Section 5.1 masking invariants on both `ws://` and `wss://`, closing on mismatch with `1002` |
