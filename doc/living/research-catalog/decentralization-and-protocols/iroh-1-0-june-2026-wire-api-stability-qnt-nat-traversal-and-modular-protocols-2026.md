---
slug: iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026
title: "Iroh 1.0 (June 15, 2026): Wire & Semver API Freeze, QNT QUIC-NAT-Traversal (~90% Direct Hole Punch), Modular iroh-blobs 0.90+ & 200M+ Monthly Relay Endpoints"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md
---

# `Iroh 1.0` (June 15, 2026): Wire & Semver API Freeze, `QNT` QUIC-NAT-Traversal (`~90%` Direct Hole Punch), Modular `iroh-blobs` `0.90+` & `200M+` Monthly Relay Endpoints

## Summary

After four years and 65 pre-releases, **`Iroh 1.0`** shipped stable on **June 15, 2026**, freezing both its **wire protocol** and **Rust API** under semver (`1.x` endpoints interoperate across patch versions and official Rust, Python, Node.js, Swift, and Kotlin bindings). `Iroh` dials 32-byte cryptographic public keys over **QUIC + TLS 1.3 + `QNT` (IETF QUIC-NAT-Traversal)**—achieving `~90%` direct UDP hole-punch success (`~95%` of total traffic direct) with stateless encrypted fallback relays (`200M+` monthly endpoint connections)—while decoupling `iroh-blobs` (`0.90+` rewrite with per-blob availability bitfields & `snafu` errors), `iroh-gossip`, and `iroh-docs` into standalone protocol crates.

## Architecture & Evolution

- **Dial Keys, Not IPs**:
  - IP addresses are treated strictly as ephemeral hints; node identity is a 32-byte public key.
  - Direct connection setup uses **`QNT` (QUIC-NAT-Traversal)** integrated directly into QUIC; when symmetric NATs or UDP-blocking corporate firewalls prevent hole punching, traffic falls back transparently to stateless encrypted relays over port 443.
- **Modular Protocol Split & `iroh-blobs 0.90+`**:
  - Core `iroh` focuses solely on endpoint connectivity + relay routing, while `blobs`, `docs`, and `gossip` live in independent repositories/crates (accompanied by standalone `iroh doctor` CLI diagnostics).
  - `iroh-blobs 0.90+` rewrote the filesystem and in-memory stores, replaced `anyhow` with concrete `snafu` error types (backtraces + span traces), kept `0.35` on-disk compatibility, and added a per-blob availability bitfield file for partial/resumable downloads.

## Design Trade-Offs & Failure Modes

- **Offline Peers Still Need an Always-On Mesh Peer**: Two devices never online simultaneously cannot sync directly—requiring a lightweight always-on `Iroh` endpoint on a cloud VM/homelab node as a store-and-forward peer.
- **Key Custody & Enterprise UDP Blocks**: Because Node IDs _are_ device identity, losing/leaking a key requires an explicit rotation/revocation protocol; corporate firewalls blocking UDP force port-443 relay fallback, trading away direct-path latency.
- **Mesh Observability**: Decentralized P2P traffic bypasses centralized server logs—requiring deliberate client-side telemetry/diagnostics (`iroh doctor`).

## Cross-Platform, Wasm & Android Implications

- Official **Rust**, **Kotlin (Android)**, **Swift (iOS/macOS)**, **Python**, and **Node.js** SDKs make `Iroh 1.0` directly viable for `id` desktop/Android/server nodes, with self-hostable regional relays.

## Concrete Relevance to `developing-today/code`

- **`id` P2P Transport Backbone**: Design **[`Iroh 1.0` self-hosted regional relays & always-on mesh peer topology for `id`](iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Iroh 1.0` stable release date (June 15, 2026), wire + Rust semver freeze, `QNT` QUIC-NAT-Traversal, official Rust/Python/Node.js/Swift/Kotlin bindings, modular split of `blobs`/`docs`/`gossip` + `iroh doctor`, and `iroh-blobs 0.90` store rewrite + `snafu` errors + per-blob bitfield file are verified from `iroh.computer/roadmap`, `iroh.computer/blog/iroh-blobs-0-90-changes`, `pinggy.io` (Jun 18, 2026), and `branch8.com` (Nov 11, 2026).
- **Vendor/Reported Metrics**: `~90%` direct hole-punch rate, `~95%` direct traffic share, and `200M+` monthly public-relay endpoints are reported from `n0`/Iroh 1.0 release coverage.

## Primary Citations

- [n0 / Iroh — `iroh 1.0` Roadmap & Modular Protocol Split (Updated Feb 9, 2026)](https://www.iroh.computer/roadmap)
- [n0 / Iroh — `iroh-blobs v0.90` Rewrite, `snafu` Errors & Availability Bitfields (Jul 4, 2025)](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
- [Pinggy Blog — `Iroh 1.0`: Dial Keys, Not IPs (`QNT`, `200M+` Endpoints, Jun 18, 2026)](https://pinggy.io/blog/iroh_1_0_dial_keys_not_ips/)
- [Branch8 — `Iroh 1.0` Distributed Systems Protocol & Operational Trade-Offs (Nov 11, 2026)](https://branch8.com/posts/iroh-1-0-distributed-systems-protocol-apac-infrastructure)
