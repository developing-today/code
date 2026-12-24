---
slug: iroh-1-0-and-iroh-gossip-0102-direct-quics-hyparview-plumtree-2026
title: "Iroh 1.0 (Jun 2026) & iroh-gossip 0.102 (Nov 2026): Dialing Keys Not IPs, 95% Direct Traffic & HyParView/PlumTree Fixes"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - iroh-1-0-relay-migration-and-gossip-0102-for-id.md
  - ../crosscutting/local-first-sync-and-p2p-relays.md
---

# `Iroh 1.0` (Jun 2026) & `iroh-gossip 0.102` (Nov 2026): Dialing Keys Not IPs, `95%` Direct Traffic & `HyParView`/`PlumTree` Fixes

## Summary

On **June 15, 2026**, number 0 shipped **`Iroh 1.0`**—stabilizing its core "dial devices by public-key `EndpointId`, not IP" QUIC networking layer where **~95% of transferred data flows directly peer-to-peer**—followed on **November 3, 2026** by **`iroh-gossip 0.102.0`**, fixing long-standing `HyParView`/`PlumTree` partition-recovery and tree-churn bugs ahead of `iroh-gossip`'s next wire protocol. Critically for existing deployments, **public relay support for `iroh 0.35x` ends on December 31, 2026**.

## Architecture & Evolution

- **Focused `Iroh 1.0` Core (Jun 15, 2026)**:
  - Extracted `iroh-blobs`, `iroh-gossip`, `iroh-docs`, and newer protocols like `willow` into independent repositories with separate semver lifecycles.
  - Applications compose protocols onto one `Endpoint` via `iroh::protocol::Router` dispatched by QUIC **ALPN**.
  - Open-source relays handle NAT traversal / fallback and assign new URLs on wire-breaking relay changes so older clients keep working within their support window (`0.9x` / `1.0.0-rcX` relays ended Sep 30, 2026; **`0.35x` public relays end Dec 31, 2026**).
- **`iroh-gossip 0.102.0` (Nov 3, 2026)**:
  - Dual-layered crate (`Apache-2.0`/`MIT`): sans-IO `HyParView` + `PlumTree` state machine (`proto`) plus `net` transport over `iroh` connections.
  - **Key Correctness Fixes**:
    - `#192`: Nodes that lost all neighbors previously stayed isolated until app rejoin; they now rejoin via bootstrap peers or recent neighbors, and proactively seek peers _before_ hitting zero neighbors (including after failed dials).
    - First peer shuffle moved from **`60 s` -> `1 s`** after join to populate backup peers rapidly.
    - `#207`: Links added to the broadcast tree after a slow message now remain attached instead of triggering repeated cut/re-add churn; late messages from former neighbors no longer re-add them.

## Design Trade-Offs & Failure Modes

- **Relay Sunset Risk**: Any production `id` binary still pinned to `iroh 0.35x` and relying on public n0 relays loses fallback connectivity after **Dec 31, 2026** unless upgraded to `1.0` or pointed at self-hosted relays.
- **Upcoming `iroh-gossip` Wire Break**: `0.102.0` is explicitly the _last_ release on the current gossip wire protocol.

## Cross-Platform, Wasm & Android Implications

- `Iroh 1.0` targets native Linux/macOS/Windows/Android plus browser Wasm compilation over standard browser APIs; direct QUIC hole-punching minimizes mobile and cloud egress bills.

## Concrete Relevance to `developing-today/code`

- **`id` Urgent Audit**: Track **[`Iroh 1.0` upgrade & `0.35x` Dec 31, 2026 public relay sunset audit for `id`](iroh-1-0-relay-migration-and-gossip-0102-for-id.md)** immediately.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Iroh 1.0` release date (Jun 15, 2026), `0.35x` public relay EOL (Dec 31, 2026), `0.9x`/`1.0.0-rcX` EOL (Sep 30, 2026), `iroh-gossip 0.102.0` (Nov 3, 2026) fixes (`#192`, `#207`, `1 s` first shuffle, last release on current wire protocol), and `HyParView`/`PlumTree` sans-IO split are verified from `iroh.computer/blog` and `github.com/n0-computer/iroh-gossip`.
- **Vendor Claim**: `95%` direct-transfer ratio and `>500k` monthly unique nodes are reported by number 0 in their official release posts.

## Primary Citations

- [Iroh Blog — `Iroh 1.0`: Dial Keys, Not IPs (Jun 15, 2026)](https://www.iroh.computer/blog/v1)
- [Iroh Blog — A New `iroh-gossip` Release (`0.102.0`) and the Road to `1.0` (Nov 3, 2026)](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)
- [GitHub — `n0-computer/iroh-gossip` (`HyParView` + `PlumTree` Sans-IO Crate)](https://github.com/n0-computer/iroh-gossip)
