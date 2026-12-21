# RFC 9110: `426 Upgrade Required`, `Upgrade`, and `101 Switching Protocols`

- **Track / Cells**: Track E (`E253`, `E254`, `E255`)
- **Batch**: `21513-b192` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Semantics of `426 Upgrade Required` and `Upgrade`

RFC 9110 Section 15.5.22 defines **`426 Upgrade Required`** as a client error indicating that the server refuses to process the request using the current protocol, but may be willing to do so after the client switches to a required protocol.

- **Mandatory `Upgrade` header**: A server generating `426` MUST include an `Upgrade` header field (Section 7.8) listing the required protocol token(s) in descending preference order (for example `Upgrade: websocket` or `Upgrade: TLS/1.3, HTTP/1.1`), paired with `Connection: Upgrade` when speaking HTTP/1.1.
- **Protocol layer scope**: `426` signals a requirement to change the transport or wire protocol (such as WebSocket, TLS, or HTTP version), not an application-level payload schema mismatch (which belongs under `400` or `422`).

## 2. Handshake Transition via `101 Switching Protocols`

When a client invites a protocol switch in HTTP/1.1 by sending `Connection: Upgrade` and `Upgrade: <protocol>`:

1. If the server accepts, it replies with **`101 Switching Protocols`** (RFC 9110 Section 15.2.2) echoing `Connection: Upgrade` and `Upgrade: <selected-protocol>` (plus protocol-specific handshake headers such as `Sec-WebSocket-Accept`).
2. Immediately after the `101` header block terminates, both peers stop framing bytes as HTTP/1.1 and switch the underlying TCP stream to the negotiated protocol.
3. Because `Upgrade` and `Connection` are **hop-by-hop** headers, reverse proxies (such as Nginx) strip them by default unless explicitly configured to use `proxy_http_version 1.1` and forward both `Upgrade` and `Connection`. Misconfigured proxies defaulting to HTTP/1.0 are the most frequent operational cause of unexpected `426` failures on WebSocket routes.

## 3. HTTP/2 and HTTP/3 Divergence

- **HTTP/1.1 only**: The `Upgrade` / `101` mechanism is explicitly disallowed in HTTP/2 and HTTP/3 because multiplexed streams share a single transport connection.
- **Modern equivalents**: Protocol selection for HTTP/2 (`h2`) and HTTP/3 (`h3`) occurs via TLS ALPN during connection setup (or prior knowledge for cleartext `h2c`, whose HTTP/1.1 upgrade path is deprecated). Tunneling protocols such as WebSocket (`websocket`) and MASQUE (`connect-udp`, `connect-ip`) over HTTP/2 and HTTP/3 use **Extended CONNECT** with the `:protocol` pseudo-header instead of `Upgrade`.

## 4. Primary Sources

- RFC 9110: HTTP Semantics (Sections 7.8, 15.2.2, 15.5.22): https://www.rfc-editor.org/info/rfc9110/
- MDN Web Docs (`426 Upgrade Required`): https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/426
- MDN Web Docs (`Upgrade` Header): https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Upgrade
