---
slug: nats-server-212-to-215-pqc-mldsa-xwing-jetstream-and-n-only-patch-policy-2026
title: "NATS Server 2.12–2.15 (2025–Dec 2026): Post-Quantum ML-DSA/X-Wing Auth, JetStream sync: always & N-Only Patch Policy"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - nats-215-pqc-mldsa-and-agent-job-routing-for-fleet.md
  - ../crosscutting/local-first-sync-and-p2p-relays.md
---

# `NATS Server 2.12`–`2.15` (2025–Dec 2026): Post-Quantum `ML-DSA`/`X-Wing` Auth, JetStream `sync: always` & `N`-Only Patch Policy

## Summary

From **`NATS Server 2.12`** (Sep 2025) through **`2.15`** (Sep 17, 2026) and late-2026 releases, NATS added **atomic batch publishing, counters, schedules**, a major **reliability & `sync: always` overhaul (`2.15`)**, and full **post-quantum cryptography (`ML-DSA` JWTs/NKeys + `X-Wing` auth-callout encryption, `#9004`)**—while announcing on **December 15, 2026** that starting **January 15, 2027**, patch releases will drop `N-1` and cover **only the current minor (`N`)** after a 30-day transition window.

## Architecture & Evolution

- **Feature & Reliability Arc (`2.12` -> `2.15`)**:
  - **`2.12` (Sep 2025) & `2.14` (Apr 2026)**: Atomic & fast batch publishing, counters, schedules.
  - **`2.15` (Sep 17, 2026)**: Deliberately reliability-focused—reworked stream scale/move/peer-remove flows, improved stream backups & source-recreate detection, faster replicated streams under `sync: always`, lock-free concurrent account connect/disconnect (`#8905`), non-blocking consumer lookups (`#8939`), bulk per-subject filestore expiration updates (`#8950`), hot-reloadable `js_ack_fc_v2` (`#8999`), and domain-scoped leafnode mirror/source replies (`#8973`).
- **Post-Quantum Cryptography (`#9004`)**:
  - Operator, account, and user JWTs support **`ML-DSA`** signatures; clients and leafnodes can authenticate with **`ML-DSA` NKeys**; auth callouts support `ML-DSA` + **`X-Wing`** encryption with **dual-key gradual migration** preserving account identity (`allowed_algorithms` exposed in `/varz`, `alt_ids` in `/idz`).
- **Agent & Edge Patterns (Oct 2026)**:
  - **`Cordum`** (Oct 26, 2026) demonstrated using NATS purely as the auditable messaging bus between API gateway, scheduler, and workers while keeping human-in-the-loop approval policy in the control plane; standalone NATS + JetStream also bridges edge MQTT/Sparkplug B without leaf nodes.

## Design Trade-Offs & Failure Modes

- **Faster Upgrade Cadence Mandatory (Jan 15, 2027)**: Dropping `N-1` patch support (leaving only a 30-day overlap after each minor release) means `Fleet`/homelab Nix pins must track current `N` minors promptly to receive security fixes.
- **Clock Skew & OCSP**: New `ocsp.allowed_clockskew` (default `30 s`, `#9014`) highlights NTP discipline requirements for stapled route/gateway peers.

## Cross-Platform, Wasm & Android Implications

- Single Go binary runs effortlessly on x86_64/ARM64 homelab/edge nodes; WebSocket transport enables browser/Wasm clients while leafnodes bridge intermittent edge links.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & `Super`**: Evaluate **[`NATS 2.15` (`ML-DSA`/`X-Wing` PQC, `sync: always`, and `Cordum`-style approval-separated agent job routing)](nats-215-pqc-mldsa-and-agent-job-routing-for-fleet.md)** and automate minor-version tracking before the Jan 15, 2027 `N`-only patch shift.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `NATS 2.12` (Sep 2025), `2.14` (Apr 2026), `2.15` (Sep 17, 2026: reworked scale/move/peer-remove, `sync: always` perf), `#9004` (`ML-DSA` JWTs/NKeys + `X-Wing` auth callouts + dual-key migration), `#9014`/`#8905`/`#8939`/`#8999`/`#8973`, `Cordum` (Oct 26, 2026), and Dec 15, 2026 `N`-only patch policy (effective Jan 15, 2027, 30-day transition) are verified from `nats.io/blog/` and `github.com/nats-io/nats-server/releases`.

## Primary Citations

- [GitHub — `nats-io/nats-server` Releases (`#9004` `ML-DSA`/`X-Wing` PQC & JetStream Fixes)](https://github.com/nats-io/nats-server/releases)
- [NATS Blog — `NATS Server 2.15` Release (Sep 17, 2026), `Cordum` Agent Routing (Oct 26, 2026) & `N`-Only Patch Policy (Dec 15, 2026)](https://nats.io/blog/)
