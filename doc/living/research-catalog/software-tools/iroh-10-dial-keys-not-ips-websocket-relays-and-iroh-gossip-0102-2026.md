---
slug: iroh-10-dial-keys-not-ips-websocket-relays-and-iroh-gossip-0102-2026
title: "Iroh 1.0 (Jun 2026) & iroh-gossip 0.102.0 (Nov 2026): Dial Keys Not IPs, 95% Direct Transfer, WebSocket + ECN Relays & 0.35x Relay Sunset"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - iroh-10-upgrade-audit-before-035-relay-sunset-for-id.md
  - blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026.md
---

# `Iroh 1.0` (Jun 2026) & `iroh-gossip 0.102.0` (Nov 2026): Dial Keys Not IPs, `95%` Direct Transfer, WebSocket + ECN Relays & `0.35x` Relay Sunset

## Summary

On June 15, 2026, n0 shipped **`Iroh 1.0`**—a stable, Rust-native QUIC P2P networking stack ("dial keys, not IPs") where **~95% of transferred data flows directly between devices** (bypassing cloud egress), while standardizing relay transport on **WebSockets + ECN congestion bytes + challenge-response auth** and spinning out **`iroh-blobs`**, **`iroh-gossip`** (`v0.102.0`, Nov 3, 2026), and **`iroh-docs`** into independently versioned repositories. Crucially, public relay support for **`v0.35x` sunsets on December 31, 2026** (and `v0.9x`/`1.0.0-rcX` ended September 30, 2026).

## Architecture & Evolution

- **Core Focus ("Nothing Left to Remove")**:
  - Evolved from an IPFS reimplementation into a lean direct-connection primitive dialing peers by cryptographic node IDs, with ~500,000 monthly unique nodes hitting public relays (and ~2x including partner-hosted relays).
  - Protocols (`iroh-blobs`, `iroh-gossip`, `iroh-docs`, plus community protocols like Willow) live in separate repos with independent semver stability tracks.
- **Final Relay Wire Protocol (`0.91.0` -> `1.0`)**:
  - Standardized strictly on **WebSockets** for relay connections (Rust `edition2024`).
  - Added a **server-issued random challenge** signed by clients to prevent a malicious relay operator from replaying auth credentials to another relay.
  - Added an **ECN byte** to every relayed datagram (`ClientToRelayDatagram` / `DatagramBatch`), enabling future relay congestion signaling.

## Design Trade-Offs & Failure Modes

- **Urgent Public Relay Sunsets**: Public relays for `v0.35x` shut down **Dec 31, 2026**, and `v0.9x`/`1.0.0-rcX` ended **Sep 30, 2026**. Apps pinned to pre-`1.0` releases without self-hosted relays will lose NAT traversal immediately after sunset.
- **Public Relay Rate Limits**: n0's public relays are rate-limited for relayed traffic (subject to change without notice); production apps should run self-hosted open-source `iroh-relay` binaries or hosted Iroh services.

## Cross-Platform, Wasm & Android Implications

- `Iroh 1.0` targets native Linux/macOS/Windows/Android plus browser Wasm compilation over standard WebSocket/WebTransport APIs—ideal for `id`'s cross-device sync and `#28437` ROC Arcade P2P netplay.

## Concrete Relevance to `developing-today/code`

- **Immediate `id` Upgrade Check**: Audit **[`id` & `developing-today/code` for `Iroh 1.0` upgrade before the Dec 31, 2026 `0.35x` relay sunset](iroh-10-upgrade-audit-before-035-relay-sunset-for-id.md)** and evaluate self-hosting `iroh-relay` on homelab/Cloudflare infra.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Iroh 1.0` release (Jun 15, 2026), `v0.35x` public relay sunset (Dec 31, 2026), `v0.9x`/`1.0.0-rcX` sunset (Sep 30, 2026), `iroh-gossip v0.102.0` (Nov 3, 2026), WebSocket-only relay + ECN byte + server-challenge auth (`v0.91.0`, Aug 1, 2025), and Rust `edition2024` are verified from `iroh.computer/blog`.
- **Vendor Claims**: ~95% direct data transfer ratio and ~500K monthly unique nodes are reported by n0 on `iroh.computer/blog`.

## Primary Citations

- [Iroh Blog — `Iroh 1.0`: Dial Keys, Not IPs (Jun 15, 2026, Relay Sunset Schedule)](https://www.iroh.computer/blog/v1)
- [Iroh Blog — `iroh 0.91.0`: WebSockets, Challenge Auth & ECN Relays (Aug 1, 2025)](https://www.iroh.computer/blog/iroh-0-91-0-the-last-relay-break)
- [Iroh Blog — `iroh-gossip 0.102.0` and the Road to 1.0 (Nov 3, 2026)](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)
- [Iroh Blog — `Iroh 1.0` Roadmap (Modular Protocol Repos & Wasm)](https://www.iroh.computer/blog/road-to-1-0)
