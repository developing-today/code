# P2P NAT Traversal, QUIC Hole Punching & Stateless Relays (Tailscale DERP & Iroh Relay)

- **Status:** `Deep Research Complete (r2)`
- **Category:** `protocol-standard`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`tailscale-derp-relay-protocol.md`](tailscale-derp-relay-protocol.md), [`iroh.md`](../software-tools/iroh.md), [`webtransport-webrtc.md`](webtransport-webrtc.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Direct peer-to-peer connectivity across consumer routers, CGNAT, and corporate firewalls must overcome two obstacles: **stateful firewalls** (allowing outbound traffic while dropping unsolicited inbound packets) and **NAT translation tables** (rewriting source IP:port 5-tuples) ([Tailscale — How NAT Traversal Works](https://tailscale.com/blog/how-nat-traversal-works)). Modern P2P stacks (**Tailscale** and **Iroh**) replace brittle manual port forwarding and heavy stateful TURN allocations with a two-stage architecture: **instant encrypted connectivity over stateless HTTPS/WebSocket relays (`TCP 443`)**, followed by **asynchronous UDP/QUIC hole punching** that upgrades the path to direct P2P transparently without dropping active streams ([Iroh NAT Traversal Docs](https://docs.iroh.computer/concepts/nat-traversal), [Iroh Relays Docs](https://docs.iroh.computer/concepts/relays)).

## 2. Architecture, Mechanics & NAT Matrix

### 2.1 Easy NAT vs. Hard NAT & Birthday-Paradox Probing

| Peer A NAT                                | Peer B NAT                                | Direct Hole Punching? | Required Technique                                                                                                                                      |
| :---------------------------------------- | :---------------------------------------- | :-------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Easy (Endpoint-Independent Mapping)**   | **Easy (Endpoint-Independent Mapping)**   | Yes (reliable)        | Simultaneous outbound UDP packets via STUN/relay-reflected IP:port                                                                                      |
| **Easy (Endpoint-Independent Mapping)**   | **Hard (Endpoint-Dependent / Symmetric)** | Often yes             | **Birthday-paradox probing** across multiple candidate ports on the Easy side ([Pinggy NAT Traversal](https://pinggy.io/blog/how_nat_traversal_works/)) |
| **Hard (Endpoint-Dependent / Symmetric)** | **Hard (Endpoint-Dependent / Symmetric)** | Generally no          | **Encrypted stateless relay fallback** (DERP / Iroh Relay over TCP 443)                                                                                 |
| **UDP-blocked corporate firewall**        | Any                                       | No direct UDP         | **TCP 443 HTTPS → WebSocket relay** ([Iroh FAQ](https://docs.iroh.computer/about/faq))                                                                  |

### 2.2 Why Relays Come _First_ (Not Last)

- **Zero-wait startup**: In classic ICE/WebRTC, applications wait for candidate gathering and connectivity checks before sending payload bytes. In **Iroh** and **Tailscale**, data flows immediately over the end-to-end encrypted relay (QUIC over TLS 1.3 treats the relay as "just another UDP socket") while hole punching runs in parallel and upgrades the path moments later ([Iroh FAQ](https://docs.iroh.computer/about/faq)).
- **Mobility resilience**: When a laptop or Android device switches from Wi-Fi to 5G (or renews a DHCP lease), the direct UDP path breaks; the relay seamlessly carries packets for the 1–3 seconds required to re-punch a direct path instead of causing a connection outage ([Iroh FAQ](https://docs.iroh.computer/about/faq)).
- **Stateless horizontal scaling**: Unlike application servers or databases, Iroh/DERP relays store zero application state and cannot decrypt end-to-end TLS 1.3 / Noise payloads; if a relay dies, endpoints reconnect to another relay with zero data loss ([Iroh Relays Docs](https://docs.iroh.computer/concepts/relays)).

### 2.3 Socket Sharing & Keepalive Timers

- **Direct socket control**: Hole punching requires sending STUN/discovery probes and payload packets from the **same UDP socket** so the NAT creates a single reusable 5-tuple mapping ([Tailscale — How NAT Traversal Works](https://tailscale.com/blog/how-nat-traversal-works)).
- **Keepalive interval**: Although RFC 4787 recommends ≥2 minutes for UDP NAT mappings, real-world consumer routers frequently expire idle UDP entries in **~30 seconds**, requiring periodic lightweight keepalives to keep punched paths alive ([Pinggy NAT Traversal](https://pinggy.io/blog/how_nat_traversal_works/)).

## 3. Failure Modes & Operational Gotchas

1. **Removing relays entirely breaks introduction**: Disabling relays does not merely remove fallback — it removes the signaling/introduction channel peers use to exchange reflective addresses and coordinate simultaneous outbound packets ([Iroh FAQ](https://docs.iroh.computer/about/faq)).
2. **Broken router ALGs**: Legacy Application Layer Gateways rewrite IP addresses inside unencrypted packet payloads; STUN mitigates this via `XOR-MAPPED-ADDRESS` XORed with a magic cookie ([Pinggy NAT Traversal](https://pinggy.io/blog/how_nat_traversal_works/)).
3. **Browser sandbox restriction**: While Iroh runs in browsers over relays, **WebRTC remains the only browser API capable of direct UDP hole punching** due to W3C raw-socket restrictions ([Iroh FAQ](https://docs.iroh.computer/about/faq)).

## 4. Cross-Platform, Wasm & Android Implications

- **Native & Android**: Direct UDP socket control + QUIC connection migration gives ~90% direct P2P connectivity (vendor-reported by Iroh: "roughly 9 out of 10 networking conditions allow a direct connection") with instant relay fallback on strict cellular CGNAT ([Iroh Relays Docs](https://docs.iroh.computer/concepts/relays)).
- **Browser / Wasm**: Pair Iroh WebSocket relays (over TCP 443) for immediate reliable sync with WebRTC DataChannels where browser-to-browser direct hole punching is needed.

## 5. Evidence Quality & Source Separation

- **Verified facts**: Endpoint-independent vs. endpoint-dependent NAT mechanics, `XOR-MAPPED-ADDRESS`, 30-second real-world NAT expiry vs. RFC 4787 2-minute guidance, Iroh's TCP 443 HTTPS-to-WebSocket relay upgrade, end-to-end QUIC/TLS 1.3 encryption, stateless relay architecture, and browser WebRTC hole-punching exclusivity are verified from Tailscale and Iroh official documentation.
- **Vendor-reported figures**: Iroh's "roughly 9 out of 10 networking conditions allow a direct connection" is vendor-reported; actual direct-path ratios depend on regional mobile carrier CGNAT deployment.

## 6. Related Entities for Recursive Discovery

- [`tailscale-derp-relay-protocol.md`](tailscale-derp-relay-protocol.md) — Tailscale's DERP framing and how Iroh Relay evolved from it.
- **RFC 4787 & RFC 5389/8489 (STUN)** — NAT behavioral requirements and `XOR-MAPPED-ADDRESS` discovery.
- **QUIC Address Discovery & Connection Migration (RFC 9000)** — Native transport-layer path migration across Wi-Fi/cellular handoffs.

## Supplemental: Relevance to `developing-today/code`

- **`id` & `Super` P2P sync**: Running self-hosted stateless Iroh relays on `Fleet` (or regional edge VMs) on `TCP 443` gives `id` and `Super` immediate zero-wait peer connectivity, smooth Wi-Fi-to-5G handoffs, and full data-residency control while offloading ~90% of steady-state bulk traffic to direct P2P QUIC.

## 7. Primary Citations & Links

- [How NAT Traversal Works — Tailscale Blog](https://tailscale.com/blog/how-nat-traversal-works)
- [NAT Traversal — Iroh Docs](https://docs.iroh.computer/concepts/nat-traversal)
- [Relays — Iroh Docs](https://docs.iroh.computer/concepts/relays)
- [FAQ — Iroh Docs](https://docs.iroh.computer/about/faq)
- [How Does NAT Traversal Work? — Pinggy Blog](https://pinggy.io/blog/how_nat_traversal_works/)
