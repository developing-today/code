# Research Supplement: IETF RFC 8828 -- WebRTC IP Address Handling Requirements

- **Batch**: `21513-b613` (`Track B`, cells `B811-B813`, backfill for released `21513-b612`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - IETF RFC 8828 (Standards Track, January 2021; J. Uberti) -- https://www.rfc-editor.org/info/rfc8828/
  - IETF Datatracker (`draft-ietf-rtcweb-ip-handling`) -- https://datatracker.ietf.org/doc/draft-ietf-rtcweb-ip-handling/12/

## 1. Privacy Threat Model in ICE Candidate Gathering

Because WebRTC's Interactive Connectivity Establishment (ICE) uses STUN (RFC 5389) and TURN (RFC 5766) to probe multiple network paths, it can expose IP addresses beyond those visible to normal HTTP traffic. RFC 8828 classifies three leakage vectors:

1. **Multihomed / Split-Tunnel VPNs**: WebRTC can discover both the VPN's public IP and the underlying ISP public IP when the OS routes over multiple interfaces.
2. **Private NAT Addresses**: Clients behind NAT can leak local RFC 1918 private addresses via host candidates.
3. **Proxy Bypass**: When a client uses an RFC 1919 application proxy (or enterprise TURN server) while direct Internet access remains reachable, STUN checks can bypass the proxy and reveal the client's public IP.

## 2. Policy Modes and Normal Routing Enforcement

RFC 8828 balances privacy against peer-to-peer media performance rather than disabling WebRTC outright. To enforce normal IP routing in privacy-restricted modes (Modes 2 and 3), implementations bind peer-to-peer sockets to wildcard addresses (`0.0.0.0` for IPv4, `::` for IPv6) so the OS routes WebRTC packets along the same default interface as HTTP traffic while still allowing STUN and TURN to operate.

## 3. Application Robustness Guidelines

- **Dual-Transport TURN**: Applications SHOULD deploy TURN servers supporting both UDP and TCP so sessions remain connectable under Modes 3 and 4.
- **Host-Candidate Detection**: Applications SHOULD inspect gathered ICE candidates for host candidates; their absence signals Mode 3 or Mode 4 operation for diagnostics and fallback handling.
