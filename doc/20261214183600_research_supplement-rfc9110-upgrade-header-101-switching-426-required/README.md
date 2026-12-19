# Research Supplement: RFC 9110 Section 7.8 -- `Upgrade` Header (`101` & `426`)

- **Batch**: `21513-b170` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E223`-`E225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) (STD 97, June 2022), Section 7.8 (`Upgrade`), Section 15.2.2 (`101 Switching Protocols`), and Section 15.5.22 (`426 Upgrade Required`), detailing HTTP/1.1 in-band protocol switching rules, hop-by-hop proxy constraints, and why HTTP/2 and HTTP/3 replace `Upgrade` with ALPN and Extended `CONNECT`.

## 2. Syntax, Hop-by-Hop `Connection` Requirement & HTTP/1.0 Rule (`E223`)

- **ABNF & descending preference**: `Upgrade = #protocol` where `protocol = protocol-name ["/" protocol-version]`, listed in descending order of preference. Recipients SHOULD match `protocol-name` case-insensitively.
- **Mandatory `Connection: Upgrade`**: Because `Upgrade` is strictly a hop-by-hop header, a sender of `Upgrade` `MUST` also include the `Upgrade` connection option in the `Connection` header field (Section 7.6.1) so intermediaries do not blindly forward it across hops. Reverse proxies must terminate an inbound upgrade and initiate a separate upgrade on the upstream hop.
- **HTTP/1.0 ignore rule**: A server that receives an `Upgrade` header in an HTTP/1.0 request `MUST` ignore it.

## 3. `101 Switching Protocols` vs `426 Upgrade Required` (`E224`)

- **Advisory client request & `101` acceptance**: A server `MAY` ignore a client's `Upgrade` header and serve the request over HTTP/1.1; a client cannot force a switch. When the server agrees, it responds with `101 Switching Protocols`, echoes `Connection: upgrade` and the selected protocol in `Upgrade`, and switches the byte stream immediately after the response headers. A server `MUST NOT` switch protocols unless the received request's semantics can be honored by the new protocol (e.g., an `OPTIONS` request can be honored by any protocol).
- **Server-required switch (`426 Upgrade Required`)**: A server refusing to perform a request on the current protocol returns `426 Upgrade Required` with an `Upgrade` header (and `Connection: Upgrade`) listing acceptable protocols in descending preference. Unlike `301`/`308` redirects to an `https://` origin, `426` requests switching protocols on the same URL and connection.

## 4. HTTP/2, HTTP/3 & Modern Protocol Negotiation (`E225`)

- **HTTP/1.1-only mechanism**: `Upgrade` and `101 Switching Protocols` are specific to HTTP/1.1. HTTP/2 and HTTP/3 do not support the `Upgrade` header or `101` status code; they negotiate application protocols during the TLS handshake via ALPN.
- **WebSocket & MASQUE over HTTP/2 and HTTP/3**: While WebSocket (`websocket`) remains the dominant HTTP/1.1 `Upgrade` consumer (and `h2c` cleartext HTTP/2 upgrade is deprecated in favor of prior knowledge), HTTP/2 and HTTP/3 tunnel WebSocket and MASQUE (`connect-udp`, `connect-ip`, `connect-ethernet`) streams using Extended `CONNECT` with the `:protocol` pseudo-header.

## 5. Actionable Engineering Takeaways

1. **Reject HTTP/1.1 upgrades missing `Connection: upgrade` or sent over HTTP/1.0**: Prevents proxy desynchronization and protocol-smuggling edge cases.
2. **Use `301`/`308` + HSTS rather than `426` to enforce HTTPS**: Browsers do not implement in-band HTTP-to-TLS upgrades via `426`.
3. **Plan dual-path WebSocket/tunneling support for HTTP/1.1 vs HTTP/2+**: Pair RFC 9110 `Upgrade` on HTTP/1.1 listeners with Extended `CONNECT` (`:protocol`) on HTTP/2 and HTTP/3 listeners.

## 6. References

- [RFC 9110: HTTP Semantics (IETF Datatracker HTML)](https://datatracker.ietf.org/doc/html/rfc9110)
- [HTTP.DEV: HTTP Protocol Upgrade Mechanism](https://http.dev/protocol-upgrade)
