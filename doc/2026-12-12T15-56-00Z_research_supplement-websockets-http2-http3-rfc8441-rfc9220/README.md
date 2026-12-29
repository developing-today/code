# Track C Supplement (C88-C90): Bootstrapping WebSockets over HTTP/2 (RFC 8441) & HTTP/3 (RFC 9220)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Protocols) -- `C88`, `C89`, `C90`
- **Created**: 2026-12-12T15:56:00Z

## 1. Scope & Motivation

Classic HTTP/1.1 WebSockets (`Upgrade: websocket`, `101 Switching Protocols`)
hijack the entire underlying TCP connection, forcing every WebSocket channel to
open a dedicated TCP+TLS handshake and preventing stream multiplexing. RFC 8441
(HTTP/2) and RFC 9220 (HTTP/3) replace `Upgrade` with the **Extended `CONNECT`
method** carrying a `:protocol = websocket` pseudo-header, allowing multiple
WebSockets and regular HTTP requests to share a single multiplexed HTTP/2 or
QUIC connection.

## 2. Extended `CONNECT` Handshake & `SETTINGS` Negotiation (`C88`)

| Element                                         | RFC 8441 (HTTP/2) / RFC 9220 (HTTP/3) Rule                                                                                 | Failure / Fallback Behavior                                                                                       |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| **`SETTINGS_ENABLE_CONNECT_PROTOCOL` (`0x08`)** | Server MUST advertise setting `0x08 = 1` before a client sends Extended `CONNECT`                                          | Sending Extended `CONNECT` before receiving `0x08 = 1` is a **malformed request** (stream error)                  |
| **Required Pseudo-Headers**                     | `:method = CONNECT`, `:protocol = websocket`, `:scheme`, `:path`, `:authority`                                             | Unlike classic `CONNECT`, `:authority` does NOT open a raw TCP tunnel to that host; it names the target authority |
| **WebSocket Headers**                           | `sec-websocket-version: 13`, optional `sec-websocket-protocol`, `sec-websocket-extensions`, `origin`                       | `Sec-WebSocket-Key`, `Sec-WebSocket-Accept`, `Upgrade`, and `Connection` headers are **omitted**                  |
| **Success / Unsupported Response**              | Server responds with `200 OK` (not `101 Switching Protocols`) to start framing WebSocket bytes inside stream `DATA` frames | If `:protocol` is unknown/unsupported despite `0x08 = 1`, server SHOULD respond `501 Not Implemented`             |

## 3. HTTP/2 vs. HTTP/3 Transport Trade-Offs (`C89`)

- **HTTP/2 (RFC 8441)**: Multiplexes WebSocket streams over one TCP+TLS
  connection, cutting handshake latency and memory per tab, but all streams
  still share a single TCP congestion/retransmission queue (TCP head-of-line
  blocking on packet loss).
- **HTTP/3 (RFC 9220)**: Runs each WebSocket on an independent QUIC
  bidirectional stream, eliminating cross-stream head-of-line blocking when a
  single packet is lost -- while still keeping ordered, reliable delivery inside
  each WebSocket stream.
- **Discovery Limitation**: Receiving `SETTINGS_ENABLE_CONNECT_PROTOCOL = 1`
  proves the server supports Extended `CONNECT` (which is also used by
  `connect-udp` and `webtransport`), _not_ necessarily `:protocol = websocket`.
  Clients must handle `501` or `405` cleanly and fall back to HTTP/1.1
  `Upgrade: websocket` when needed.

## 4. Proxy & Server Deployment Checklist (`C90`)

- **End-to-End Proxy Alignment**: Reverse proxies and CDNs terminating HTTP/2
  or HTTP/3 must either translate Extended `CONNECT` (`:protocol = websocket`)
  to HTTP/1.1 `Upgrade: websocket` for legacy origins, or forward Extended
  `CONNECT` over HTTP/2 to backends that advertise `0x08 = 1`.
- **Stream Flow Control & Timeouts**: Configure HTTP/2 / QUIC idle timeouts and
  per-stream flow-control windows for long-lived WebSockets so proxies do not
  reap quiet connections or stall bursty bidirectional streams.

## 5. Primary References

- IETF RFC 8441 -- Bootstrapping WebSockets with HTTP/2:
  https://datatracker.ietf.org/doc/html/rfc8441
- IETF RFC 9220 -- Bootstrapping WebSockets with HTTP/3:
  https://datatracker.ietf.org/doc/draft-ietf-httpbis-h3-websockets/
  | Element | RFC 8441 (HTTP/2) / RFC 9220 (HTTP/3) Rule | Failure / Fallback Behavior |
  | --- | --- | --- |
  | **`SETTINGS_ENABLE_CONNECT_PROTOCOL` (`0x08`)** | Server MUST advertise setting `0x08 = 1` before a client sends Extended `CONNECT` | Sending Extended `CONNECT` before receiving `0x08 = 1` is a **malformed request** (stream error) |
  | **Required Pseudo-Headers** | `:method = CONNECT`, `:protocol = websocket`, `:scheme`, `:path`, `:authority` | Unlike classic `CONNECT`, `:authority` does NOT open a raw TCP tunnel to that host; it names the target authority |
  | **WebSocket Headers** | `sec-websocket-version: 13`, optional `sec-websocket-protocol`, `sec-websocket-extensions`, `origin` | `Sec-WebSocket-Key`, `Sec-WebSocket-Accept`, `Upgrade`, and `Connection` headers are **omitted** |
  | **Success / Unsupported Response** | Server responds with `200 OK` (not `101 Switching Protocols`) to start framing WebSocket bytes inside stream `DATA` frames | If `:protocol` is unknown/unsupported despite `0x08 = 1`, server SHOULD respond `501 Not Implemented` |
  `connect-udp` and `webtransport`), _not_ necessarily `:protocol = websocket`.
