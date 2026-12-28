# Research Supplement: RFC 8887 -- JMAP Subprotocol for WebSocket (C502-C504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b379` / `C502-C504` (Track C)
- **Primary Sources**:
  - K. Murchison, _A JSON Meta Application Protocol (JMAP) Subprotocol for WebSocket_, RFC 8887 (Proposed Standard, August 2020): https://www.rfc-editor.org/info/rfc8887/
  - IETF Datatracker (`draft-ietf-jmap-websocket-07`): https://datatracker.ietf.org/doc/draft-ietf-jmap-websocket/07/

## 1. Subprotocol Registration and Transport Binding

RFC 8887 defines the IANA-registered WebSocket subprotocol identifier `jmap` for carrying JMAP API requests, API responses, and optional push notifications over a persistent WebSocket connection:

- **Bidirectional Compression**: Unlike HTTP/1.1 or HTTP/2 where client-to-server request compression is not standardized across intermediaries, JMAP over WebSocket can negotiate RFC 7692 (`permessage-deflate`) to compress both requests and responses.
- **Binary Data Boundary**: Binary uploads and downloads are **not** multiplexed onto the WebSocket connection; clients continue to use separate HTTP requests/streams per RFC 8620 Section 6.
- **Authentication & TLS**: Authentication uses standard HTTP credentials supplied during the WebSocket opening handshake. Implementations MUST use TLS 1.2 or higher (following BCP 195), and servers SHOULD support TLS 1.3 or higher.

## 2. Message Framing and Correlation

Because WebSocket frames are asynchronous and can carry interleaved requests, responses, and server-initiated push events, RFC 8887 extends JMAP Core objects with explicit type and correlation properties:

- **Requests**: Extended with `"@type": "Request"` and an optional client-chosen `"id"` string.
- **Responses**: Extended with `"@type": "Response"` and `"requestId"`, which the server MUST echo when the corresponding Request supplied an `"id"`.
- **Push Notifications**: Clients opt in on the active socket by sending a `WebSocketPushEnable` message containing `"@type": "WebSocketPushEnable"`, `"dataTypes"` (`String[]|null`), and an optional `"pushState"` token. When `"pushState"` is supplied and stale relative to server state, the server immediately emits a catch-up `StateChange` notification.

## 3. Architecture and Verification Notes

- Always include a unique `"id"` on every pipelined `"Request"` frame and correlate replies strictly by `"requestId"` rather than assuming FIFO ordering across concurrent server workers.
- Bound inbound frame sizes and enforce `permessage-deflate` decompression limits to prevent zip-bomb memory amplification on long-lived WebSocket sessions.
  - K. Murchison, _A JSON Meta Application Protocol (JMAP) Subprotocol for WebSocket_, RFC 8887 (Proposed Standard, August 2020): https://www.rfc-editor.org/info/rfc8887/
