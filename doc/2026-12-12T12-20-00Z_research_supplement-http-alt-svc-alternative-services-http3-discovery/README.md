# Track C Supplement (C79-C81): HTTP Alt-Svc Alternative Services (RFC 7838) & HTTP/3 Discovery (RFC 9114)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Protocols) -- `C79`, `C80`, `C81`
- **Created**: 2026-12-12T12:20:00Z

## 1. Scope & Motivation

HTTP Alternative Services (RFC 7838) decouple an origin's logical identity
(`scheme`, `host`, `port`) from the network endpoint and transport protocol used
to serve its resources. In modern deployments, `Alt-Svc` is the primary
in-band mechanism (alongside DNS `HTTPS` records) by which an HTTPS origin over
TCP advertises an authoritative HTTP/3 endpoint over QUIC/UDP (RFC 9114
Section 3.1.1).

## 2. Header Syntax, Parameters & Lifecycle (`C79`)

| Element                       | Specification (RFC 7838 / RFC 9114)                                                                                    | Operational Behavior                                                                                                                             |
| ----------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`Alt-Svc` Header**          | `Alt-Svc: h3=":443"; ma=86400` (comma-separated list of `protocol-id="host:port"` entries; empty host means same host) | Advertises equivalent alternative endpoints; ALPN tokens are percent-encoded if non-token octets appear                                          |
| **`ma` (Max-Age)**            | Delta seconds of freshness; defaults to **24 hours (86400 s)** when omitted                                            | Bounds how long clients cache the alternative service mapping                                                                                    |
| **`persist=1`**               | Only `"1"` is valid (other values MUST be ignored)                                                                     | Instructs clients not to discard cached alternative services across network configuration changes                                                |
| **`Alt-Svc: clear`**          | Case-sensitive token `clear`                                                                                           | Invalidates all cached alternative services for the origin immediately                                                                           |
| **`Alt-Used` Request Header** | `Alt-Used: host[:port]` sent by clients using an alternative service                                                   | Tells the server which alternative authority was selected, aiding loop detection and routing                                                     |
| **`421 Misdirected Request`** | Returned when an alternative server cannot serve the requested origin                                                  | Client MAY retry at the origin or another alternative regardless of method idempotency; any `Alt-Svc` header on a `421` response MUST be ignored |

HTTP/2 `ALTSVC` frame vs. `Alt-Svc` header:

- RFC 7838 Section 4 defines an HTTP/2 `ALTSVC` frame processed hop-by-hop that
  replaces cached alternatives for an origin. RFC 7838 warns against mixing
  `Alt-Svc` headers and `ALTSVC` frames simultaneously because receipt order is
  unpredictable.

Primary references:

- RFC 7838 -- HTTP Alternative Services: https://www.rfc-editor.org/rfc/rfc7838
- RFC 9114 -- HTTP/3 (Section 3.1.1 HTTP Alternative Services): https://datatracker.ietf.org/doc/html/rfc9114

## 3. Common Deployment & Security Pitfalls (`C80`)

- **Advertising HTTP/3 Without Matching TLS Authority**: An alternative service
  for an `https` origin MUST present a valid TLS certificate covering the origin
  hostname and negotiate the advertised ALPN (`h3`); otherwise the client MUST
  treat the alternative connection as failed.
- **Silent Downgrade When UDP/443 Is Blocked**: If a corporate firewall drops
  UDP/443, clients fall back to the TCP origin. Monitor both QUIC handshake
  success rates and fallback latency so broken UDP routing does not add
  connection-race overhead.
- **Forgetting `Alt-Svc: clear` During Rollback**: When decommissioning an
  HTTP/3 or canary edge port, omitting `Alt-Svc: clear` leaves clients retrying
  the retired endpoint until `ma` expires (up to 24h+ if `persist=1` was set).

## 4. Alternative Services Guidelines for ID (`C81`)

1. **Advertise `Alt-Svc: h3=":443"; ma=86400` on Same-Host HTTPS Responses**:
   Pair with DNS `HTTPS` records so returning clients use HTTP/3 immediately and
   first-visit clients upgrade on subsequent connections.
2. **Use Conservative `ma` Values During Rollouts & Emit `clear` on Rollback**:
   Start with short `ma` (e.g., `ma=300` to `ma=3600`) without `persist=1` until
   QUIC telemetry is clean, and emit `Alt-Svc: clear` when disabling an endpoint.
3. **Never Emit `Alt-Svc` on `421 Misdirected Request` Responses**: Ensure edge
   proxies strip or omit `Alt-Svc` on `421` responses and verify TLS SAN
   alignment across all alternative authorities.
   | Element | Specification (RFC 7838 / RFC 9114) | Operational Behavior |
   | --- | --- | --- |
   | **`Alt-Svc` Header** | `Alt-Svc: h3=":443"; ma=86400` (comma-separated list of `protocol-id="host:port"` entries; empty host means same host) | Advertises equivalent alternative endpoints; ALPN tokens are percent-encoded if non-token octets appear |
   | **`ma` (Max-Age)** | Delta seconds of freshness; defaults to **24 hours (86400 s)** when omitted | Bounds how long clients cache the alternative service mapping |
   | **`persist=1`** | Only `"1"` is valid (other values MUST be ignored) | Instructs clients not to discard cached alternative services across network configuration changes |
   | **`Alt-Svc: clear`** | Case-sensitive token `clear` | Invalidates all cached alternative services for the origin immediately |
   | **`Alt-Used` Request Header** | `Alt-Used: host[:port]` sent by clients using an alternative service | Tells the server which alternative authority was selected, aiding loop detection and routing |
   | **`421 Misdirected Request`** | Returned when an alternative server cannot serve the requested origin | Client MAY retry at the origin or another alternative regardless of method idempotency; any `Alt-Svc` header on a `421` response MUST be ignored |
