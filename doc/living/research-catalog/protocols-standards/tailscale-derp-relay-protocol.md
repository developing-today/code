# Tailscale DERP (Detoured Encrypted Routing Protocol) & Iroh Relay Convergence

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `protocol-standard`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`p2p-nat-traversal-hole-punching-derp-iroh-relays.md`](p2p-nat-traversal-hole-punching-derp-iroh-relays.md), [`iroh.md`](../software-tools/iroh.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**DERP (Detoured Encrypted Routing Protocol)** is Tailscale's general-purpose encrypted packet relay over `HTTPS` (`TCP 443`), routing frames strictly by destination public key rather than IP address ([Tailscale — How NAT Traversal Works](https://tailscale.com/blog/how-nat-traversal-works)). **Iroh Relay** originated from DERP's design and evolved into a stateless HTTPS-to-WebSocket packet relay for end-to-end encrypted QUIC endpoints ([Iroh Relays Docs](https://docs.iroh.computer/concepts/relays), [Iroh FAQ](https://docs.iroh.computer/about/faq)).

## 2. Architecture / Mechanics (Starter Summary)

- **Key-addressed forwarding**: Clients authenticate with their public key and register at a "home relay"; peers send encrypted packets to that key via the home relay while simultaneously probing direct UDP paths.
- **Pending deep research**: Wire framing differences between Tailscale `derper` and `iroh-relay`, QUIC-over-WebSocket head-of-line blocking under loss, rate-limiting/DoS protection on self-hosted relays, and Cloudflare Tunnel / edge ingress compatibility.

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs with [`p2p-nat-traversal-hole-punching-derp-iroh-relays.md`](p2p-nat-traversal-hole-punching-derp-iroh-relays.md) for self-hosting stateless `Fleet` P2P relays on `TCP 443`.

## 4. Primary Citations & Links

- [How NAT Traversal Works — Tailscale Blog](https://tailscale.com/blog/how-nat-traversal-works)
- [Relays — Iroh Docs](https://docs.iroh.computer/concepts/relays)
