# Feature: `ws.connect` and `net.connect` request contracts (#21547)

## 2026-12-09T22:10:00Z Intent

`net.connect` is registered in the catalog (`CLASS_NET_OUT`, outside the
default ceiling), but it is staged with no executor and fails as `unknown_cap`.
There is no capability at all for an outbound WebSocket. As a result, protocol
viewers (gopher, gemini, telnet, ssh) and GraphQL or chat bridges can only reach
remote sockets through host-side proxy routes. Issue #21547 asks for
capability-gated outbound WebSocket and TCP/TLS clients.

## 2026-12-09T22:10:00Z Plan

1. **Slice 1 (this change):** the pure contracts in `id-caps/src/ws_connect.rs`.
   - **`validate_ws_connect`:** accepts `ws`/`wss` URLs only, with no
     credentials and no fragment. It takes up to 8 `Sec-WebSocket-Protocol`
     tokens, each offered once. The message cap defaults to 64 KiB and may go up
     to 1 MiB, the same as the host's own WebSocket endpoints. The idle timeout
     runs from 1 s to 300 s and defaults to 60 s.
   - **`ws_entry_admits`:** matches a WebSocket URL against the `http.fetch`
     allowlist as its HTTP twin (`ws` as `http`, `wss` as `https`), so a bare
     entry admits only ports 80 and 443.
   - **`check_negotiated_protocol`:** applies the RFC 6455 §4.1 rule. A server
     may choose one of the offered subprotocols or none. Anything else fails the
     connection with `protocol_not_offered`.
   - **`validate_net_connect` and `net_entry_admits`:** check the catalog's
     host, port and protocol arguments (`tls` by default, or `tcp`). A raw socket
     needs an allowlist entry that names its port, because a bare host is a web
     entry.
   - **`MAX_OUTBOUND_SOCKETS_PER_WORLD = 8`:** bounds open sockets of both kinds
     in one world.
2. **Slice 2:** a catalog entry for `ws.connect` (`net.out`, excluded from the
   default ceiling), with its arguments schema and the `ws.send` and
   `ws.subscribe` names.
3. **Slice 3:** an async executor in `id-worlds` for both kinds of socket, built
   on `tokio-tungstenite` and `tokio` TCP with rustls. It re-checks the
   allowlist on every handshake redirect, enforces the frame cap and idle
   timeout, delivers frames as subscription events, and removes `net.connect`
   from `STAGED_NO_EXECUTOR`.
4. **Slice 4:** move one protocol viewer off its proxy route as the end-to-end
   proof.

The stable refusal reasons are `malformed_args`, `malformed_url`,
`too_many_protocols`, `protocol_invalid`, `duplicate_protocol`,
`message_cap_out_of_range`, `idle_timeout_out_of_range`, `host_invalid`,
`port_invalid` and `protocol_not_allowed` (all bad-args), plus
`protocol_not_offered` (failed).

## 2026-12-09T23-40-00Z Progress: slice 2, catalog entry

`ws.connect` is now in the provider catalog beside `net.connect`: a
`Request` provider, `Join` scope, off by default, class `net.out`,
purity `ExternalIo`, source `External`. Its argument schema is `url`
(required string), `protocols` (list), `max_message_bytes` and
`idle_timeout_ms` (unsigned integers). `protocols` needed a new
`ArgumentType::Array`, which the broker checks with `is_array()` and
declarations render as `list`. Its bounds carry the per-message cap
and the per-world socket limit. It is staged with no executor until
slice 3.

## 2026-12-16T19-30-00Z Progress: slice 3, the WebSocket executor

`ws.connect` now runs. `ws.send` and `ws.close` join it in the catalog,
with the same scope, ceiling, class, purity and source.

- **ws.connect:** checks the contract, the per-world limit of 8 sockets
  (`too_many_sockets`) and the allowlist (`host_not_allowed`) before any
  dial. It then connects over TCP, adds TLS with the ring provider and
  WebPKI roots for `wss`, and runs the opening handshake with the
  message cap as tungstenite's message and frame limit. The handshake
  follows no redirects. The result is `{socket, protocol}`, with the
  chosen subprotocol checked against the offer. Failures are
  `connect_timeout` (10 s for the whole open), `connect_failed`,
  `tls_failed`, `handshake_failed` and `protocol_not_offered`.
- **ws.send:** takes `socket` and exactly one of `text` or base64 `data`
  (`one_of_text_or_data`). It checks the socket's own cap
  (`message_too_large`) and queues the message, refusing with
  `send_queue_full` past 32 waiting messages, `unknown_socket` or
  `socket_closed`.
- **ws.close:** takes `socket`. The slot frees at once, and no event
  follows.
- **Inbound:** each socket has a pump task. Server messages arrive as
  `{"cap":"ws","socket":n,"type":"text","text":...}` or
  `"type":"binary"` with base64 `data`. Every close the program did
  not ask for arrives once as `"type":"closed"` with a reason:
  `remote_closed`, `idle_timeout`, `message_too_large`,
  `connection_failed` or `send_failed`. A message whose event would pass
  the 64 KiB event cap closes its socket with `message_too_large`.
  Inbound messages wait while capability results are queued behind
  the fuel limit. Withdrawing the `ws.connect` grant closes every socket.

Sockets live in memory only, so a reopened world starts with none.
`net.connect` stays staged for slice 3b.

## 2026-12-16T21-00-00Z Progress: slice 3b, the raw socket executor

`net.connect` now runs in `id-worlds/src/world/ws_client.rs`, beside
the WebSocket executor, and is off the staged list.

- `net.connect` takes `host`, `port` and an optional `protocol`
  (`tls`, the default, or `tcp`). The allowlist entry must name the
  port. TLS is checked against the WebPKI roots, as for `wss://`.
- `net.send` takes `{socket, data}` with base64 bytes, at most 64 KiB
  decoded. `net.close` takes `{socket}`.
- Bytes read arrive as `{"cap":"net","socket","type":"data","data"}`
  events, at most 16 KiB each, and a close the program did not ask for
  as a `closed` event with a reason, as for WebSockets.
- Both kinds share socket ids and the eight-socket limit. A `ws.*`
  call cannot name a raw socket, nor a `net.*` call a WebSocket.
- Withdrawing one kind's connect grant closes that kind's sockets only.
- An idle raw socket closes after the WebSocket default of 60 s; the
  contract has no per-socket idle setting yet.

## 2026-12-16T22-00-00Z Progress: slice 4, the end-to-end proof

No protocol viewer route dials a remote socket today: the gopher and
gemini routes in `id-web` only parse text a client already has. So
there is no proxy to move, and slice 4 proves the path in the world
actor instead (`id-worlds/src/world/actor/execution/socket_tests.rs`):

- A world whose operator lists `127.0.0.1:<port>` sends a Gopher
  selector with `net.send` and reads the whole menu back as `net` data
  events, then one `closed` event when the server hangs up.
- A world without the `net.connect` grant is refused before any dial.
- Withdrawing `net.connect` closes the raw sockets at their next report
  and leaves an open WebSocket alone.

A Roc protocol viewer that uses `net.connect` directly is the natural
next step, as an app of its own.
