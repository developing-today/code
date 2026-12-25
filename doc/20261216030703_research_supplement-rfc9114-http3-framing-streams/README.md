# Research Supplement: RFC 9114 -- HTTP/3

- **Batch**: `21513-b235` | **Track**: `E` (`E310`-`E312`)
- **Primary Sources**:
  - [RFC 9114: HTTP/3](https://www.rfc-editor.org/info/rfc9114/)
  - [IETF Datatracker: RFC 9114](https://datatracker.ietf.org/doc/html/rfc9114)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. E310 -- QUIC Stream Mapping and Control Streams

RFC 9114 maps HTTP semantics onto QUIC (RFC 9000), delegating stream multiplexing, flow control, and transport security to QUIC so packet loss on one request stream does not head-of-line block unrelated streams.

- **Request Streams (Client-Initiated Bidirectional QUIC Streams)**: Each HTTP request/response exchange fully consumes a single client-initiated bidirectional QUIC stream. A client MUST send only one request per stream; a server sends zero or more interim (`1xx`, no content/trailers) responses followed by a single final response. Multiple requests or a response after a final response MUST be treated as malformed.
- **Unidirectional Control Streams**: Connection-wide frames travel on dedicated unidirectional control streams (one per endpoint). After the QUIC connection is established, each endpoint MUST send a `SETTINGS` frame as the initial frame of its HTTP control stream.
- **QPACK Unidirectional Streams**: Header compression uses QPACK (RFC 9204) over separate unidirectional encoder/decoder streams so dynamic-table updates can be processed asynchronously without blocking unrelated request streams.

## 2. E311 -- Message Framing, Pseudo-Headers, and `CONNECT` Tunnels

- **Valid Frame Ordering**: Request and response messages are framed using `HEADERS` (initial header section), zero or more `DATA` frames (content), and an optional trailing `HEADERS` frame (trailers). A `DATA` frame before `HEADERS`, or any `HEADERS`/`DATA` frame after trailing `HEADERS`, MUST trigger connection error `H3_FRAME_UNEXPECTED`.
- **No `Transfer-Encoding`**: HTTP/1.1 transfer codings are undefined in HTTP/3; the `Transfer-Encoding` header field MUST NOT be used.
- **Pseudo-Headers & `CONNECT`**: Control data uses `:`-prefixed pseudo-headers (`:method`, `:scheme`, `:authority`, `:path`, `:status`). For `CONNECT` tunnels, `:method` MUST be `"CONNECT"`, `:scheme` and `:path` MUST be omitted, and `:authority` MUST carry `host:port`. Once `2xx` is returned, only `DATA` frames (and explicitly permitted extension frames) are allowed on the stream; any other known frame triggers `H3_FRAME_UNEXPECTED`, and upstream TCP errors (`RST`) map to stream error `H3_CONNECT_ERROR`.

## 3. E312 -- Graceful Shutdown (`GOAWAY`) and Spec-Gen Invariants

- **Graceful Shutdown via `GOAWAY`**: Before closing an HTTP/3 connection, the terminating endpoint SHOULD send a `GOAWAY` frame on its control stream carrying the stream ID (or push ID) boundary so the peer knows which in-flight requests were processed vs. safe to retry on a new connection.
- **Extension and Unknown Frames**: Unknown frame types (including reserved GREASE frames) MAY appear before, after, or interleaved with request/push frames and MUST be ignored unless an extension defines otherwise.
- **Spec-Gen Invariants**: Any HTTP/3 state machine or proxy conformance test suite MUST enforce: (1) `SETTINGS` strictly as the first frame on each control stream, (2) one request/final-response pair per bidirectional request stream, (3) `H3_FRAME_UNEXPECTED` on invalid frame sequencing or non-`DATA` frames inside established `CONNECT` streams, and (4) rejection of `Transfer-Encoding` headers.
