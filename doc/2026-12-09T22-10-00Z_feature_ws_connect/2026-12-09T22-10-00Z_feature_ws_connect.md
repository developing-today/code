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
