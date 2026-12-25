# Research Supplement: RFC 9110 HTTP `Upgrade`, `101 Switching Protocols` & `426 Upgrade Required`

- **Batch**: `21513-b152` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E199`-`E201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110 (HTTP Semantics)](https://datatracker.ietf.org/doc/html/rfc9110) ([RFC Editor canonical copy](https://www.rfc-editor.org/rfc/rfc9110)) for protocol switching on HTTP/1.1 connections: the `Upgrade` header field, `101 Switching Protocols`, `426 Upgrade Required`, and gateway boundaries when bridging HTTP/1.1 with HTTP/2 and HTTP/3.

## 2. Hop-by-Hop `Upgrade` and `101 Switching Protocols` (`E199`)

- **Client offer**: On HTTP/1.1, a client requests a protocol switch by sending both `Connection: Upgrade` (case-insensitive token) and `Upgrade: <protocol>` (for example, `Upgrade: websocket` or `Upgrade: connect-tcp`).
- **Server acceptance (`101 Switching Protocols`)**: If the server agrees to switch, it sends `HTTP/1.1 101 Switching Protocols` with `Connection: Upgrade` and `Upgrade: <selected-protocol>`. Immediately after the `101` response header block terminates, the underlying transport switches to the new protocol framing.
- **No-switch fallback**: If the server ignores `Upgrade` or returns a non-`101` response (for example, `200 OK` or an error status), no protocol switch occurs and the client may continue using the HTTP/1.1 connection normally.

## 3. Server Enforcement with `426 Upgrade Required` (`E200`)

- When a server refuses to process a request over the current protocol but is willing to do so after the client upgrades, it responds with `426 Upgrade Required`.
- A `426` response must include an `Upgrade` header field listing the required protocol(s) alongside `Connection: Upgrade` (for example, `Upgrade: HTTP/3.0` or `Upgrade: connect-tcp`), allowing clients to detect the protocol requirement programmatically rather than parsing error prose.

## 4. Intermediary, Proxy, and HTTP/2 / HTTP/3 Boundaries (`E201`)

- **Hop-by-hop scope**: `Upgrade` applies strictly to the immediate transport hop (`Connection: Upgrade`). Reverse proxies and gateways must not blindly forward `Upgrade` headers or treat a `101` response as an ordinary HTTP message body.
- **HTTP/2 and HTTP/3 incompatibility**: Multiplexed transports (RFC 9113 HTTP/2 and RFC 9114 HTTP/3) do not support HTTP/1.1 hop-by-hop `Upgrade` on individual streams. Protocols such as WebSocket and `connect-tcp` instead use Extended `CONNECT` negotiated via `SETTINGS_ENABLE_CONNECT_PROTOCOL`.
- **Gateway translation**: A reverse proxy terminating HTTP/2 or HTTP/3 in front of an HTTP/1.1 backend must either translate Extended `CONNECT` to HTTP/1.1 `Upgrade` (only after observing `101` from the origin) or return `501 Not Implemented` / `426 Upgrade Required` cleanly rather than leaking hop-by-hop headers across protocol versions.

## 5. Actionable Engineering & Lint Takeaways

1. **Always pair `Upgrade` with `Connection: Upgrade` on HTTP/1.1**: Missing `Connection: Upgrade` violates hop-by-hop stripping rules and causes intermediary desynchronization.
2. **Never forward `Upgrade` blindly across HTTP/2 or HTTP/3 hops**: Enforce protocol-specific translation (Extended `CONNECT`) or explicit rejection at the gateway boundary.
3. **Emit `Upgrade` headers on every `426 Upgrade Required` response**: Ensure clients receive machine-readable protocol requirements.

## 6. References

- [IETF Datatracker: RFC 9110 - HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110)
- [RFC Editor: RFC 9110](https://www.rfc-editor.org/rfc/rfc9110)
