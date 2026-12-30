---
slug: iroh-10-to-14-quic-multipath-blobs-security-2026
title: "Iroh 0.90 to 1.4.0 (2025–2026): Dial-by-Key QUIC (noq), QUIC Multipath, iroh-blobs irpc Rewrite & EventMask Security Fix"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - iroh-gossip-10-pubsub-mobile-overlay.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Iroh `0.90` to `1.4.0` (2025–2026): Dial-by-Key QUIC (`noq`), QUIC Multipath, `iroh-blobs` `irpc` Rewrite & `EventMask` Security Fix

## Summary

**Iroh** (`n0-computer/iroh`, dual MIT/Apache-2.0 Rust) replaces fragile IP-based networking with **dial-by-public-key (`EndpointId`)** QUIC connections (built on `noq`), automatic NAT hole-punching, open/self-hostable `iroh-relay` fallbacks, and DNS/Pkarr discovery (`iroh-dns-server`). Across 2025–2026 it graduated from the `0.90` canary rewrite through **QUIC Multipath (`0.96.0`, Jan 2026)** and **`1.0` RCs** to **`iroh 1.4.0`** (Oct 13, 2026), while shipping a critical October 2026 `iroh-blobs` security fix for unauthorized blob pushes.

## Architecture & Evolution

- **Core Transport & Discovery**:
  - Workspace splits cleanly into `iroh` (hole-punching + endpoint dialing), `iroh-relay` (production relay client/server), `iroh-base` (`EndpointId`, `RelayUrl`), and `iroh-dns-server` (`dns.iroh.link` DNS/Pkarr resolution).
  - Composable ALPN protocols layered on top: `iroh-blobs` (BLAKE3 verified blob transfer from KB to TB), [`iroh-gossip`](iroh-gossip-10-pubsub-mobile-overlay.md) (phone-friendly pub/sub overlays), and `iroh-docs` (eventually-consistent KV over `iroh-blobs`).
- **2025–2026 Milestone Timeline**:
  - `iroh-blobs 0.90` (Jun 27, 2025): Complete rewrite of filesystem and in-memory blob stores with namespaced `irpc` client sub-APIs (tags, remote ops, multi-peer downloads, individual blobs).
  - `iroh 0.91`–`0.95` (Jul–Oct 2025): Standards-aligned relays, `ConnectionPool` (`max_connections`, `idle_timeout`, `connect_timeout`), zero-copy `Bytes` stream traits, and `irpc` provider event hooks (`EventMask` hash allow-listing).
  - **`iroh 0.96.0` (Jan 27, 2026)**: Added **QUIC Multipath** ahead of `1.0.0-rc.0` (Apr 17, 2026) and `1.0.0-rc.1` (May 19, 2026).
  - **Production `1.x` Era (Sep–Nov 2026)**: Iroh Services Pro shared authenticated relays (Sep 1, 2026), **`iroh-blobs` security patch (Oct 2, 2026)**, **`iroh 1.4.0` (Oct 13, 2026)** with security updates and improved local networking, and `iroh-gossip` road to `1.0` (Nov 2, 2026).

## Design Trade-Offs & Failure Modes

- **Critical `iroh-blobs` Push-Authorization Bug (Fixed Oct 2, 2026)**: A bug in the `iroh-blobs` `EventMask` allowed _any_ remote peer to push blobs into a provider's store—underscoring why providers must stay patched and enforce explicit hash/peer allow-lists fail-closed.
- **Unbounded Connection Leaks**: Direct `endpoint.connect` calls can exhaust sockets under high peer churn; apps should wrap connections in `ConnectionPool` with explicit `max_connections` and `idle_timeout`.

## Cross-Platform, Wasm & Android Implications

- Pure Rust (`cargo add iroh`) targeting Linux, macOS, Windows, Android, and iOS; browser Wasm cannot open raw UDP hole-punched sockets directly and must bridge via WebTransport/WebSocket relays.

## Concrete Relevance to `developing-today/code`

- **Direct Device-to-Device Sync (`id`, `fleet`, homelab)**: `iroh 1.4.0` + self-hosted `iroh-relay` (on our homelab/Cloudflare edge) lets personal devices and `fleet` nodes dial each other by `EndpointId` with QUIC multipath and BLAKE3 verified blobs—avoiding static IP/VPN fragility.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Workspace crate layout (`noq`, `iroh-relay`, `iroh-dns-server`), `iroh-blobs 0.90` (`2025-06-27`) `irpc` rewrite, `0.95` `ConnectionPool`/`EventMask`, `0.96.0` (`2026-01-27`) QUIC Multipath, `1.0.0-rc.0`/`rc.1`, Oct 2, 2026 `iroh-blobs` `EventMask` unauthorized-push security fix, `iroh 1.4.0` (`2026-10-13`), and `iroh-gossip` (`2026-11-02`) are verified from `github.com/n0-computer/iroh` and `iroh.computer/blog`.

## Primary Citations

- [GitHub — `n0-computer/iroh` Workspace & Architecture](https://github.com/n0-computer/iroh)
- [Iroh Blog — `iroh 1.4.0`, `iroh-blobs` Security Fix & `0.96` QUIC Multipath Timeline](https://www.iroh.computer/blog)
- [Iroh — `iroh-blobs 0.95` ConnectionPool & Provider Events (Oct 13, 2025)](https://www.iroh.computer/blog/iroh-blobs-0-95-new-features)
- [Iroh — `iroh-blobs 0.90` Rewrite & `irpc` Upgrade Guide (Jul 4, 2025)](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
