# Track C Supplement (C52-C54): Encrypted DNS (DoH/DoT), SVCB/HTTPS Records & Happy Eyeballs v2

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, P2P, Sync & Transport) -- `C52`, `C53`, `C54`
- **Created**: 2026-12-12T02:59:00Z

## 1. Scope & Motivation

Plaintext UDP/53 DNS exposes peer hostnames to on-path eavesdropping and tampering,
while naive sequential IPv6-then-IPv4 connection logic stalls for tens of seconds on
broken dual-stack networks. Modern DNS standards -- DoT, DoH, SVCB/HTTPS records,
and Happy Eyeballs v2 -- simultaneously improve privacy, protocol negotiation speed,
and dual-stack reliability for ID clients and relay discovery.

## 2. Encrypted DNS & Service Binding Standards (`C52`)

| Standard                 | RFC      | Transport / Record Type                        | Key Capability                                                                                                                |
| ------------------------ | -------- | ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **DNS over TLS (DoT)**   | RFC 7858 | Dedicated TLS over TCP port 853                | Encrypts stub-to-recursive DNS queries against eavesdropping and MITM tampering                                               |
| **DNS over HTTPS (DoH)** | RFC 8484 | DNS wire messages mapped onto HTTPS (port 443) | Traverses restrictive firewalls blocking port 853; shares HTTP/2 or HTTP/3 connection pooling                                 |
| **SVCB / HTTPS RRs**     | RFC 9460 | DNS RR types 64 (`SVCB`) and 65 (`HTTPS`)      | Advertises alternative endpoints, ALPN (`h3`/`h2`), ports, apex aliasing (`SvcPriority=0`), and ECH keys before the first RTT |
| **Happy Eyeballs v2**    | RFC 8305 | Dual-stack client connection algorithm         | Interleaves IPv6 and IPv4 connection attempts concurrently with a short resolution/connection stagger                         |

Primary references:

- RFC 7858 (DNS over Transport Layer Security -- DoT): https://www.rfc-editor.org/info/rfc7858/
- RFC 8484 (DNS Queries over HTTPS -- DoH): https://www.rfc-editor.org/rfc/rfc8484
- RFC 9460 (SVCB and HTTPS DNS Resource Records): https://www.rfc-editor.org/info/rfc9460/
- RFC 8305 (Happy Eyeballs Version 2): https://www.rfc-editor.org/info/rfc8305/

## 3. SVCB/HTTPS Pre-Connection Discovery (`C53`)

Historically, clients had to complete a full TCP+TLS+HTTP/2 handshake just to learn
via `Alt-Svc` that a server supported HTTP/3 (QUIC). RFC 9460 `HTTPS` (type 65) and
`SVCB` (type 64) records convey `alpn`, `port`, `ipv4hint`/`ipv6hint`, and `ech`
parameters directly in DNS:

- **Zero-RTT Protocol Upgrade**: Clients discover HTTP/3/QUIC support and alternative
  ports on the initial DNS lookup rather than paying an extra HTTP/2 round trip.
- **Apex Aliasing**: `AliasMode` (`SvcPriority = 0`) allows zone apexes to alias to
  a CDN or relay target hostname cleanly, solving `CNAME`-at-apex restrictions (keep
  alias chains short to avoid resolver hop limits).

## 4. Dual-Stack & Resolver Recommendations for ID (`C54`)

1. **Always Race Dual-Stack Connects (Happy Eyeballs v2)**: Never block sequentially
   on a dead IPv6 route before trying IPv4; interleave AAAA/A lookups and stagger
   concurrent connect attempts per RFC 8305 so broken IPv6 paths add milliseconds
   rather than 30-second timeouts.
2. **Encrypted Resolver Support**: Support system resolver by default with opt-in
   DoH/DoT fallback for peer discovery and relay bootstrap in hostile or captive
   networks.
3. **Publish `HTTPS` RRs for Hosted ID Endpoints**: Advertising `alpn="h3,h2"` via
   RFC 9460 `HTTPS` records lets modern clients connect over QUIC on the very first
   request.
   | Standard | RFC | Transport / Record Type | Key Capability |
   | --- | --- | --- | --- |
   | **DNS over TLS (DoT)** | RFC 7858 | Dedicated TLS over TCP port 853 | Encrypts stub-to-recursive DNS queries against eavesdropping and MITM tampering |
   | **DNS over HTTPS (DoH)** | RFC 8484 | DNS wire messages mapped onto HTTPS (port 443) | Traverses restrictive firewalls blocking port 853; shares HTTP/2 or HTTP/3 connection pooling |
   | **SVCB / HTTPS RRs** | RFC 9460 | DNS RR types 64 (`SVCB`) and 65 (`HTTPS`) | Advertises alternative endpoints, ALPN (`h3`/`h2`), ports, apex aliasing (`SvcPriority=0`), and ECH keys before the first RTT |
   | **Happy Eyeballs v2** | RFC 8305 | Dual-stack client connection algorithm | Interleaves IPv6 and IPv4 connection attempts concurrently with a short resolution/connection stagger |
