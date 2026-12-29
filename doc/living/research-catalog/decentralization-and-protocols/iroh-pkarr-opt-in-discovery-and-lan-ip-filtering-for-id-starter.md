# Iroh Pkarr Opt-In Discovery & LAN IP Filtering Policy for `id` and `Fleet`

- **Slug**: `iroh-pkarr-opt-in-discovery-and-lan-ip-filtering-for-id-starter`
- **Category**: P2P Discovery Privacy & Threat Modeling
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (deep dive)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Related Items**:
  - [Iroh Global Node & Content Discovery over Mainline DHT & Pkarr: BEP44, SHA-1(blake3), Privacy & Post-Quantum Limits (2026)](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
  - [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Iroh's permissionless global discovery pairs the **BitTorrent Mainline DHT** with **Pkarr** (`iroh-pkarr-node-discovery`, publishing Ed25519-signed DNS TXT records via **BEP44**) and an experimental content-discovery layer (`iroh-content-discovery`, announcing **`SHA-1(blake3_hash)`** infohashes via Mainline `announce_peer`/`get_peers`) ([Iroh Global Node Discovery](https://www.iroh.computer/blog/iroh-global-node-discovery), [Iroh Global Content Discovery, Sep 30, 2026](https://www.iroh.computer/blog/iroh-global-content-discovery), [n0-computer/iroh-content-discovery](https://github.com/n0-computer/iroh-content-discovery)). While Mainline DHT provides two decades of censorship-resistant global reachability without centralized registries, enabling it naively on user devices leaks **RFC 1918 LAN IPs (`192.168.x.x`, `10.x.x.x`, `172.16.x.x`)**, home/office **relay regions**, and **content-provider IP addresses** over unencrypted UDP packets.

This specification establishes the production discovery policy for `developing-today/code`:

1. **Default-Off Global Publishing on Client Devices**: Ephemeral `id` desktop, mobile, and browser clients keep Mainline DHT/Pkarr publishing **disabled by default**, relying on out-of-band tickets, mDNS/local discovery, or a self-hosted `iroh-dns-server` / authenticated relay.
2. **Filtered Opt-In Publishing for Always-On `Fleet` Nodes**: Designated `Fleet` infrastructure peers that opt into Pkarr publishing **must** strip RFC 1918, link-local (`169.254.0.0/16`, `fe80::/10`), and ULA (`fc00::/7`) socket addresses before signing BEP44 TXT records, publishing only routable public endpoints or the `_derp_url.iroh` relay hint.
3. **Strict Public-Only Content Discovery**: `iroh-content-discovery` (`SHA-1(blake3_hash)`) is permitted **exclusively** for public, non-sensitive artifacts (public ROC Arcade cartridges, public Nix store paths), and **prohibited** for private user blobs or `id` personal documents.

## 2. Architecture, Protocol Mechanics & Encoding Boundaries

| Discovery Mode                              | Underlying Mechanism                                               | Wire Payload & Encoding                                                              | Permitted Roles in `developing-today/code`                                                     |
| :------------------------------------------ | :----------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| **Local / LAN Discovery**                   | mDNS / local broadcast                                             | LAN socket addresses only (never leaves local broadcast domain)                      | Enabled by default on `id` desktop/Android and `Super` LAN dev                                 |
| **Ticket / Self-Hosted DNS Discovery**      | Signed node ticket or HTTPS `iroh-dns-server` (`pkarr` over HTTPS) | Ed25519-signed DNS TXT (`zbase32` Pkarr key ↔ `base32` Iroh node ID) over TLS        | **Default production mode** for `id` clients & corporate/campus networks                       |
| **Global Mainline DHT Node Discovery**      | `iroh-pkarr-node-discovery` (`pkarr` + `mainline` crates, BEP44)   | Unencrypted UDP BEP44 TXT records (`@` = direct addresses, `_derp_url.iroh` = relay) | **Opt-in only** on always-on `Fleet` peers with strict LAN-IP filter                           |
| **Global Content Discovery (Experimental)** | `iroh-content-discovery` (`announce_peer` / `get_peers`)           | Announces `SHA-1(blake3_hash)` on Mainline DHT → resolves to provider `host:port`    | **Public artifacts only** (public ROC Arcade / public Nix cache); **never** private `id` blobs |

### Address-Filtering State Machine (Before BEP44 Signing)

When a `Fleet` peer opts into global Pkarr publishing, its address publisher runs a deterministic filter before encoding the DNS TXT payload:

1. **Drop Private / Non-Routable Ranges**: Reject IPv4 `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `100.64.0.0/10` (CGNAT), `127.0.0.0/8`, `169.254.0.0/16`, and IPv6 `::1`, `fc00::/7` (ULA), `fe80::/10` (link-local).
2. **Relay-Only Fallback**: If zero publicly routable addresses remain after filtering (e.g., behind strict residential NAT), publish **only** `_derp_url.iroh` (pointing to a self-hosted or Iroh Pro relay) rather than leaking private LAN addresses.
3. **Explicit Mode Guard**: Fail closed (`DiscoveryPolicyError::PrivateBlobAnnouncementBlocked`) if any caller attempts to pass a non-public tag/namespace hash into `iroh-content-discovery`.

## 3. Trade-Offs, Failure Modes & Threat Model

| Threat / Failure Mode                      | Root Cause in Mainline DHT / Pkarr                                                                                    | Policy Mitigation                                                                                          |
| :----------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **Home / Corporate LAN Topology Leak**     | Publishing raw socket lists into public BEP44 TXT records exposes `192.168.x.x` / `10.x.x.x` subnets and relay region | Default-off on `id` clients; mandatory RFC 1918/ULA/CGNAT strip filter on opt-in `Fleet` nodes             |
| **Zero Content-Sharer Privacy**            | `iroh-content-discovery` resolves `SHA-1(blake3_hash)` directly to provider `host:port` pairs                         | Hard namespace allowlist restricting announcements to public ROC Arcade / public Nix artifacts             |
| **Enterprise / Campus Firewall Blocking**  | BitTorrent Mainline DHT uses unencrypted UDP packets routinely blocked by DPI firewalls                               | Always pair with HTTPS `iroh-dns-server` and explicit node tickets so `id` never depends solely on UDP DHT |
| **Post-Quantum Harvest-Now-Decrypt-Later** | Pkarr BEP44 records rely on Ed25519 (non-post-quantum) signatures                                                     | Treat Pkarr records strictly as public routing hints—never embed confidential metadata inside TXT records  |
| **Encoding Mismatch Bugs**                 | Iroh node IDs use `base32` while Pkarr public keys encode in `zbase32`                                                | Centralize key conversion in one tested helper module; add roundtrip property tests                        |

## 4. Cross-Platform, Wasm & Android Implications

- **Android (`id-android` / Launchpad)**: Mobile devices roam across cellular CGNAT (`100.64.0.0/10`) and untrusted Wi-Fi networks; keeping Mainline DHT publishing disabled on mobile eliminates both battery drain from UDP DHT chatter and roaming IP/region leakage.
- **Browser / Wasm (`id-web`)**: Browsers cannot open raw UDP sockets for Mainline DHT; `id-web` resolves peers via HTTPS Pkarr (`iroh-dns-server`) or WebTransport/relay tickets, keeping client discovery uniform across restricted networks.
- **Linux / Bare-Metal (`Fleet`)**: Always-on homelab/cloud `Fleet` peers with static public IPs or self-hosted relays are the sole legitimate publishers of filtered BEP44 records and public `iroh-content-discovery` announcements.

## 5. Evidence Classification

### Verified Facts

- `iroh-pkarr-node-discovery` publishes Ed25519-signed DNS TXT records via BitTorrent Mainline DHT **BEP44** (`@` direct addresses, `_derp_url.iroh` relay URL), with Iroh using `base32` and Pkarr using `zbase32` ([Iroh Global Node Discovery](https://www.iroh.computer/blog/iroh-global-node-discovery)).
- `iroh-content-discovery` announces `SHA-1(blake3_hash)` on Mainline DHT via `announce_peer`/`get_peers` and returns provider `host:port` pairs; upstream explicitly warns that Mainline DHT traffic is unencrypted/easy to block, Pkarr Ed25519 is not post-quantum, LAN IPs (`192.168.x.x`) can leak unless filtered/disabled, and content discovery provides zero sharer anonymity ([Iroh Global Content Discovery](https://www.iroh.computer/blog/iroh-global-content-discovery), [n0-computer/iroh-content-discovery](https://github.com/n0-computer/iroh-content-discovery)).
- FOSDEM 2027 (Jan 31, 2027) schedules a dedicated talk by Franz Heinzmann (`Frando`) on resolving Iroh public-key dialing over the Mainline DHT ([FOSDEM 2027 Schedule](https://fosdem.org/2027/schedule/event/fosdem-2027-13396-content-discovery-on-the-mainline-dht-for-iroh/)).

### Vendor / Community Claims

- `n0-computer` positions BitTorrent Mainline DHT as the most battle-tested permissionless global DHT (20+ years, millions of nodes) compared to newer DHT designs ([Iroh Global Content Discovery](https://www.iroh.computer/blog/iroh-global-content-discovery)).

### Speculation & Open Prototype Questions

- Lookup latency and NAT traversal success rates comparing self-hosted `iroh-dns-server` vs. filtered BEP44 Mainline DHT across our specific homelab/mobile carriers have not yet been benchmarked.

## 6. Relevance to `developing-today/code`

- **`id`**: Default `DiscoveryConfig` to `pkarr_publish = false` and `content_discovery = Disabled`, using self-hosted `iroh-dns-server` + tickets for global reachability and mDNS for LAN.
- **Fleet**: Enable filtered Pkarr publishing (`strip_non_routable_ips = true`) only on designated always-on `Fleet` relay/seed nodes, and gate `iroh-content-discovery` to public Nix binary-cache store paths.
- **Roc & ROC Arcade (`#28437`)**: Public ROC Arcade cartridges (explicitly tagged `public-arcade/*`) are an ideal safe use case for `SHA-1(blake3_hash)` Mainline DHT seeding without exposing private user state.
- **Launchpad & Super**: Launchpad Android builds enforce `pkarr_publish = false` at compile/config time; Super's local dev CLI can display a clear warning if a developer explicitly toggles global Mainline publishing on a laptop.

## 7. Primary Citations

- [Iroh Blog — Global Node Discovery (Mainline DHT & Pkarr BEP44)](https://www.iroh.computer/blog/iroh-global-node-discovery)
- [Iroh Blog — Iroh Global Content Discovery (Sep 30, 2026)](https://www.iroh.computer/blog/iroh-global-content-discovery)
- [`n0-computer/iroh-content-discovery` GitHub Repository](https://github.com/n0-computer/iroh-content-discovery)
- [FOSDEM 2027 — Content Discovery on the Mainline DHT for Iroh](https://fosdem.org/2027/schedule/event/fosdem-2027-13396-content-discovery-on-the-mainline-dht-for-iroh/)
