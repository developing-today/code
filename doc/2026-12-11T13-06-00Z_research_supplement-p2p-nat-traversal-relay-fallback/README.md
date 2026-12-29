# Supplement — Shape 2 P2P Connectivity: NAT Traversal, Hole Punching & Encrypted Relay Fallback

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track H record, §2.2 (Shape 2 — Friend Connecting via `iroh` Ticket, `IDEA-0455`) — [`doc/2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md`](../2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md)
- **Cells covered:** `H19`–`H21` (batch `21513-b18`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track H §2.2 (Shape 2, `IDEA-0455`) requires that a friend connect directly to a user's laptop world via an `iroh` ticket with **zero central application server in the data path**. In practice, both laptops sit behind home routers, carrier-grade NAT (CGNAT), or restrictive corporate firewalls. This supplement grounds Shape 2's direct-first + encrypted-relay-fallback connectivity path in five primary IETF and P2P networking specifications.

## 2. The classical IETF triad — STUN, TURN, and ICE (`H19`)

- **STUN (RFC 8489, source S2):** Allows a peer behind NAT to discover its public server-reflexive IP and UDP port (`XOR-MAPPED-ADDRESS`) by sending a lightweight binding request to an external observer.
- **TURN (RFC 8656, source S3):** Allocates a relayed transport address on an intermediary server when both peers sit behind hard symmetric (endpoint-dependent mapping) NATs or UDP-blocking firewalls that prevent direct hole punching.
- **ICE (RFC 8445, source S1):** Orchestrates candidate gathering (`host` LAN addresses, `srflx` STUN addresses, `relay` TURN addresses), exchanges candidate lists out-of-band, and runs prioritized connectivity checks to nominate the highest-priority working pair (preferring LAN direct > WAN direct > relay).

## 3. Modern P2P hole punching & relay-assisted upgrades — Tailscale DERP & libp2p DCUtR (`H20`)

- **Tailscale NAT Traversal & DERP (source S4):** Documents why starting immediately over an **encrypted relay (DERP)** while running asynchronous **disco** hole-punching probes in the background yields instant connection startup (`< 1 RTT` to relay) followed by seamless live upgrade to direct UDP once NAT pinholes open — including birthday-paradox multi-port probing against hard NATs. This is the exact architectural lineage adopted by `iroh`'s relay + direct-path upgrade engine.
- **libp2p DCUtR — Direct Connection Upgrade through Relay (source S5):** Formalizes a two-message RTT-synchronized hole-punching protocol (`CONNECT` -> `SYNC`) coordinated solely over an existing circuit relay connection, letting two NATted peers launch simultaneous outbound UDP/QUIC packets timed to arrive at each other's routers within the same half-RTT window without needing a separate centralized signaling service.

## 4. Operational guarantees for ID Shape 2 (`H21`)

| Connectivity Regime                 | Data Path                                             | Privacy / Trust Property                                             | Latency Profile                   | Source     |
| :---------------------------------- | :---------------------------------------------------- | :------------------------------------------------------------------- | :-------------------------------- | :--------- |
| **Same LAN / Wi-Fi**                | Direct host-to-host QUIC (mDNS / LAN candidates)      | End-to-end encrypted; zero external packets                          | `< 2 ms`                          | S1, S4     |
| **Cone / Easy NATs (WAN)**          | Direct UDP/QUIC after simultaneous hole punch         | End-to-end encrypted; relay sees zero app traffic after upgrade      | Direct WAN RTT                    | S2, S4, S5 |
| **Symmetric NAT / Strict Firewall** | Encrypted relay fallback (DERP / `iroh-relay` / TURN) | End-to-end QUIC/TLS encrypted; relay sees only ciphertext + peer IDs | Peer-to-relay + relay-to-peer RTT | S3, S4     |

- **Inference for ID:** Keeping Shape 2 tickets self-describing (`node_id` + direct candidate hints + optional home-relay URL) and allowing communities to self-host stateless relays preserves the "zero central app infrastructure" guarantee even when symmetric NAT forces encrypted relay fallback.

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** IETF RFC 8445 — _Interactive Connectivity Establishment (ICE)_: <https://datatracker.ietf.org/doc/html/rfc8445>
- **S2:** IETF RFC 8489 — _Session Traversal Utilities for NAT (STUN)_: <https://datatracker.ietf.org/doc/html/rfc8489>
- **S3:** IETF RFC 8656 — _Traversal Using Relays around NAT (TURN)_: <https://datatracker.ietf.org/doc/html/rfc8656>
- **S4:** Tailscale Engineering (David Anderson) — _How NAT Traversal Works_: <https://tailscale.com/blog/how-nat-traversal-works>
- **S5:** libp2p Specifications — _Direct Connection Upgrade through Relay (DCUtR)_: <https://github.com/libp2p/specs/blob/master/relay/DCUtR.md>
  | Connectivity Regime | Data Path | Privacy / Trust Property | Latency Profile | Source |
  | :--- | :--- | :--- | :--- | :--- |
  | **Same LAN / Wi-Fi** | Direct host-to-host QUIC (mDNS / LAN candidates) | End-to-end encrypted; zero external packets | `< 2 ms` | S1, S4 |
  | **Cone / Easy NATs (WAN)** | Direct UDP/QUIC after simultaneous hole punch | End-to-end encrypted; relay sees zero app traffic after upgrade | Direct WAN RTT | S2, S4, S5 |
  | **Symmetric NAT / Strict Firewall** | Encrypted relay fallback (DERP / `iroh-relay` / TURN) | End-to-end QUIC/TLS encrypted; relay sees only ciphertext + peer IDs | Peer-to-relay + relay-to-peer RTT | S3, S4 |
- **S1:** IETF RFC 8445 — _Interactive Connectivity Establishment (ICE)_: <https://datatracker.ietf.org/doc/html/rfc8445>
- **S2:** IETF RFC 8489 — _Session Traversal Utilities for NAT (STUN)_: <https://datatracker.ietf.org/doc/html/rfc8489>
- **S3:** IETF RFC 8656 — _Traversal Using Relays around NAT (TURN)_: <https://datatracker.ietf.org/doc/html/rfc8656>
- **S4:** Tailscale Engineering (David Anderson) — _How NAT Traversal Works_: <https://tailscale.com/blog/how-nat-traversal-works>
- **S5:** libp2p Specifications — _Direct Connection Upgrade through Relay (DCUtR)_: <https://github.com/libp2p/specs/blob/master/relay/DCUtR.md>
