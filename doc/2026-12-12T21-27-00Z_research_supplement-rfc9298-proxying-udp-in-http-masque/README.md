# Track C Supplement (C103-C105): RFC 9298 Proxying UDP in HTTP (MASQUE connect-udp, HTTP Datagrams & Capsules)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, HTTP, Transport & Edge Protocols) -- `C103`, `C104`, `C105`
- **Created**: 2026-12-12T21:27:00Z

## 1. Scope & Motivation

Classic HTTP `CONNECT` proxies only TCP streams, leaving UDP-based protocols
(especially QUIC and HTTP/3) unable to traverse standard HTTP proxies.
RFC 9298 (IETF MASQUE, August 2022) defines `connect-udp`, allowing HTTP
clients to tunnel UDP flows through an HTTP/1.1, HTTP/2, or HTTP/3 proxy using
HTTP Datagrams and the Capsule Protocol (RFC 9297).

## 2. Tunnel Negotiation Across HTTP Versions (`C103`)

| HTTP Version | Negotiation Mechanism                                                                                   | Success Response & Framing                                                                                                                   |
| ------------ | ------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| **HTTP/3**   | Extended `CONNECT` with `:protocol = connect-udp` (after server advertises Extended CONNECT `SETTINGS`) | `2xx` response with `Capsule-Protocol: ?1`; UDP packets carried natively in unreliable QUIC `DATAGRAM` frames (no TCP head-of-line blocking) |
| **HTTP/2**   | Extended `CONNECT` with `:protocol = connect-udp`                                                       | `2xx` response with `Capsule-Protocol: ?1`; UDP packets encapsulated in `DATAGRAM` capsules on the HTTP/2 stream (fallback over TCP)         |
| **HTTP/1.1** | `GET` with `Connection: Upgrade`, `Upgrade: connect-udp`, `Capsule-Protocol: ?1`                        | `101 Switching Protocols`; UDP packets encapsulated in `DATAGRAM` capsules                                                                   |

- **URI Template Target Encoding**: Clients identify the destination via a
  configured URI template containing `target_host` and `target_port` (for
  example, `/.well-known/masque/udp/{target_host}/{target_port}/`). Both
  variables MUST be non-empty, `target_port` MUST be `1..65535`, and IPv6
  literals in `target_host` MUST percent-encode colons (e.g.,
  `2001%3Adb8%3A%3A42`).
- **Empty Message Content**: By the Capsule Protocol contract, neither the
  `connect-udp` request nor its `2xx` response carries ordinary HTTP message
  content.

## 3. Context IDs, Socket Lifetime & Packet Filtering (`C104`)

- **Context ID `0` for UDP Payloads**: Every HTTP Datagram on a `connect-udp`
  request stream begins with a 62-bit variable-length integer **Context ID**
  (`0` to `2^62 - 1`). Standard UDP payloads MUST use **Context ID `0`**;
  non-zero Context IDs are reserved for negotiated extensions.
- **Socket-to-Stream Coupling**: The UDP proxy binds a UDP socket to the
  target and ties its lifetime directly to the HTTP request stream -- keeping
  the socket open while the stream is open, discarding any packets that do not
  match the target tuple, and closing the request stream if the OS reports the
  socket is no longer usable.
- **Reordering Tolerance**: Because datagrams can arrive before extension
  registration capsules due to packet reordering, receivers must handle
  unregistered Context IDs cleanly (bounded buffering or dropping).

## 4. Security & Deployment Considerations (`C105`)

- **Open-Relay & Amplification Risk**: Allowing unauthenticated clients to
  open UDP tunnels to arbitrary targets lets attackers spoof source attribution
  through the proxy and mount reflection/amplification attacks or probe
  internal networks (`127.0.0.0/8`, RFC 1918, link-local). RFC 9298
  recommends restricting `connect-udp` to authenticated clients and enforcing
  explicit target allow/deny policies.
- **HTTP/3 vs HTTP/2 Fallback**: Running `connect-udp` over HTTP/3 preserves
  unreliable UDP semantics for inner QUIC flows, whereas falling back to
  HTTP/2 or HTTP/1.1 encapsulates datagrams inside TCP capsules and reintroduces
  TCP-over-TCP head-of-line blocking under packet loss.

## 5. Primary References

- IETF RFC 9298 -- Proxying UDP in HTTP (August 2022):
  https://www.rfc-editor.org/info/rfc9298/
- IETF RFC 9297 -- HTTP Datagrams and the Capsule Protocol (August 2022):
  https://www.rfc-editor.org/info/rfc9297/
  | HTTP Version | Negotiation Mechanism | Success Response & Framing |
  | --- | --- | --- |
  | **HTTP/3** | Extended `CONNECT` with `:protocol = connect-udp` (after server advertises Extended CONNECT `SETTINGS`) | `2xx` response with `Capsule-Protocol: ?1`; UDP packets carried natively in unreliable QUIC `DATAGRAM` frames (no TCP head-of-line blocking) |
  | **HTTP/2** | Extended `CONNECT` with `:protocol = connect-udp` | `2xx` response with `Capsule-Protocol: ?1`; UDP packets encapsulated in `DATAGRAM` capsules on the HTTP/2 stream (fallback over TCP) |
  | **HTTP/1.1** | `GET` with `Connection: Upgrade`, `Upgrade: connect-udp`, `Capsule-Protocol: ?1` | `101 Switching Protocols`; UDP packets encapsulated in `DATAGRAM` capsules |
