# Track C Supplement (C106-C108): RFC 9484 Proxying IP in HTTP (MASQUE connect-ip, Capsules & Address Assignment)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (Networking, HTTP, Transport & Edge Protocols) -- `C106`, `C107`, `C108`
- **Created**: 2026-12-12T22:45:00Z

## 1. Scope & Motivation

Whereas RFC 9298 (`connect-udp`) proxies a single UDP flow to one host and
port, VPNs, site-to-site tunnels, and multi-protocol remote access need Layer 3
forwarding of arbitrary IP packets (TCP, UDP, ICMP, IPv4, IPv6). RFC 9484
(IETF MASQUE, October 2023) defines `connect-ip` over HTTP Datagrams and the
Capsule Protocol (RFC 9297), enabling full IP-layer tunneling multiplexed
alongside ordinary HTTPS traffic.

## 2. Control Capsules & IP Forwarding Model (`C106`)

After establishing a `connect-ip` tunnel via Extended `CONNECT` (`:protocol =
connect-ip`, returning `2xx` + `Capsule-Protocol: ?1`), endpoints exchange
three control capsules over the request stream while carrying raw IP packets in
HTTP Datagrams (Context ID `0`):

| Capsule                             | Purpose                                                              | Semantics                                                                                                 |
| ----------------------------------- | -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| **`ADDRESS_REQUEST` (type `0x02`)** | Client requests IP address assignment from its peer                  | Optionally includes a preferred address/prefix                                                            |
| **`ADDRESS_ASSIGN`**                | Assigns one or more IP prefixes to the peer's tunnel interface       | Commonly replies to `ADDRESS_REQUEST`, but endpoints MAY also send `ADDRESS_ASSIGN` unprompted            |
| **`ROUTE_ADVERTISEMENT`**           | Advertises routable destination IP prefixes and allowed IP protocols | Tells the peer which traffic should be routed into the tunnel (e.g., default route vs split-tunnel CIDRs) |

## 3. Target Scoping vs Unspecified Tunnels (`C107`)

- **Unspecified vs Scoped Target**: A `connect-ip` URI template may scope a
  tunnel to a specific target IP and IP protocol, or leave the target
  unspecified for full VPN-style routing. Most production deployments accept
  the unspecified target and enforce finer destination/protocol policies inside
  the server-side packet handler and TUN interface.
- **HTTP/3 vs HTTP/2 Fallback**: Over HTTP/3, IP packets ride in unreliable
  QUIC `DATAGRAM` frames without TCP-over-TCP head-of-line blocking; over
  HTTP/2 or HTTP/1.1, packets fall back to `DATAGRAM` capsules on the reliable
  stream.

## 4. Security & Operational Considerations (`C108`)

- **Source-Address Validation (Anti-Spoofing)**: The proxy MUST validate that
  the source IP of every client-injected IP packet belongs to the prefixes
  assigned via `ADDRESS_ASSIGN` before forwarding into the TUN device or
  upstream network.
- **MTU Headroom**: Encapsulating IP packets inside QUIC `DATAGRAM` frames
  reduces effective inner MTU (commonly targeting `1280` bytes for IPv6
  compatibility) so outer UDP packets avoid fragmentation.

## 5. Primary References

- IETF RFC 9484 -- Proxying IP in HTTP (October 2023):
  https://www.rfc-editor.org/info/rfc9484/
- IETF RFC 9297 -- HTTP Datagrams and the Capsule Protocol (August 2022):
  https://www.rfc-editor.org/info/rfc9297/
  | Capsule | Purpose | Semantics |
  | --- | --- | --- |
  | **`ADDRESS_REQUEST` (type `0x02`)** | Client requests IP address assignment from its peer | Optionally includes a preferred address/prefix |
  | **`ADDRESS_ASSIGN`** | Assigns one or more IP prefixes to the peer's tunnel interface | Commonly replies to `ADDRESS_REQUEST`, but endpoints MAY also send `ADDRESS_ASSIGN` unprompted |
  | **`ROUTE_ADVERTISEMENT`** | Advertises routable destination IP prefixes and allowed IP protocols | Tells the peer which traffic should be routed into the tunnel (e.g., default route vs split-tunnel CIDRs) |
