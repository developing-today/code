# Iroh Global Node & Content Discovery over Mainline DHT & Pkarr: BEP44, SHA-1(blake3), Privacy & Post-Quantum Limits (2026)

- **Slug**: `iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026`
- **Category**: P2P Discovery, Distributed Hash Tables, Privacy & Post-Quantum Threat Modeling
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Iroh Pkarr Opt-In Discovery & LAN IP Filtering for id Starter](./iroh-pkarr-opt-in-discovery-and-lan-ip-filtering-for-id-starter.md)
  - [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for id](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

To resolve a 32-byte Ed25519 **Iroh** node ID or content hash without a centralized directory, **n0** pairs the **BitTorrent Mainline DHT** with **Pkarr** (Public-Key Addressable Resource Records) and an experimental content-discovery stack ([Iroh Global Node Discovery](https://www.iroh.computer/blog/iroh-global-node-discovery), [n0-computer/iroh-content-discovery](https://github.com/n0-computer/iroh-content-discovery)). Node discovery publishes Ed25519-signed DNS TXT records via **BEP44** (`@` for direct addresses, `_derp_url.iroh` for relay URLs), while experimental content discovery announces **`SHA-1(blake3_hash)`** infohashes on Mainline DHT. Both mechanisms inherit Mainline's battle-tested censorship resilience—but come with stark **privacy, LAN-IP leakage, cleartext-DHT, and non-post-quantum Ed25519** trade-offs that must be explicitly gated in production apps.

## 2. Mechanism & Component Breakdown

| Layer                                | Crate / Component                                                                                | Wire & Encoding Details                                                                                                                                                                                                                                   | Key Limitation                                                                                                 |
| ------------------------------------ | ------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **Global Node Discovery**            | `iroh-pkarr-node-discovery` (`pkarr` + `mainline` crates)                                        | Publishes Ed25519-signed DNS TXT records via **BEP44** (`@` = direct addresses, `_derp_url.iroh` = relay); Iroh uses `base32` node IDs while Pkarr encodes keys in **`zbase32`** ([Iroh Blog](https://www.iroh.computer/blog/iroh-global-node-discovery)) | Publishes local LAN IPs (e.g., `192.168.x.x`) and relay region publicly unless filtered or disabled            |
| **Content Discovery (Experimental)** | `iroh-mainline-endpoint-discovery`, `udp-addr-index`, `iroh-link-gateway`, `iroh-link-extension` | Providers announce **`SHA-1(blake3_hash)`** on Mainline DHT; readers query the infohash and receive `host:port` pairs ([iroh-content-discovery](https://github.com/n0-computer/iroh-content-discovery))                                                   | **Zero sharer privacy**: anyone querying the content hash can immediately look up the provider's IP address    |
| **Transport & Crypto Surface**       | BitTorrent Mainline DHT (UDP) + Ed25519 (`BEP44`)                                                | Permissionless, minimal-dependency global DHT proven against adversarial networks                                                                                                                                                                         | Mainline DHT traffic is **unencrypted and easy to block**; Pkarr Ed25519 names are **not post-quantum secure** |

## 3. Trade-Offs & Failure Modes

- **Accidental Network Topology Exposure**: Because `iroh-pkarr-node-discovery` publishes direct socket addresses into public DNS TXT records, ephemeral laptops or homelab nodes that enable global publishing unconditionally expose RFC 1918 LAN addresses (e.g., `192.168.1.x`) and home/office relay regions—which is why Iroh keeps publishing strictly optional ([Iroh Global Node Discovery](https://www.iroh.computer/blog/iroh-global-node-discovery)).
- **Corporate Firewall & DPI Blocking**: Unencrypted Mainline DHT UDP packets are routinely flagged or dropped by enterprise and campus firewalls; apps relying exclusively on Mainline DHT without an HTTPS Pkarr relay (`iroh-dns-server`) or static node tickets will fail to discover peers on restricted networks.
- **No Content-Sharer Anonymity**: Announcing `SHA-1(blake3_hash)` on Mainline DHT exposes provider IPs to any passive observer—making `iroh-content-discovery` suitable for public open-source assets or Nix binary caches, but **unsuitable for private user documents** without an onion layer (e.g., Veilid private routes).

## 4. Concrete Relevance to `developing-today/code` (`id`, `fleet` & `super`)

- **Default to Opt-In Publishing & Self-Hosted DNS Discovery**: Keep global Mainline DHT publishing **off by default** for ephemeral `id` client devices (using ticket/relay or self-hosted `iroh-dns-server` discovery instead), and enable Pkarr publishing only for designated always-on `fleet` / homelab peers with private LAN address filtering.
- **Keep Private Blobs Off `iroh-content-discovery`**: Never announce private `id` or `super` BLAKE3 hashes on public Mainline DHT; reserve `SHA-1(blake3_hash)` public announcements strictly for public, non-sensitive artifacts (such as public ROC Arcade cartridges or public Nix store paths).

## 5. Verification & Epistemic Notes

- **Verified Facts**: `iroh-pkarr-node-discovery` (`pkarr` + `mainline` crates), BitTorrent Mainline DHT `BEP44` Ed25519-signed DNS TXT records (`@` direct addresses, `_derp_url.iroh`), Iroh `base32` vs. Pkarr `zbase32` encoding, LAN IP (`192.168.x.x`) & region exposure, optional publishing, `n0-computer/iroh-content-discovery` (`SHA-1(blake3_hash)`, `iroh-mainline-endpoint-discovery`, `udp-addr-index`, `iroh-link-gateway`, `iroh-link-extension`), and explicit warnings that Mainline traffic is unencrypted/easy to block, Pkarr Ed25519 is not post-quantum secure, and content sharing exposes provider IPs are verified directly from `iroh.computer` and `github.com/n0-computer/iroh-content-discovery`.
