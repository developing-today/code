---
title: "NATS Server 2.15 (v2.15.4, Dec 2026) Refresh: ADR-62 Desired-State Metalayer, ADR-63 Backups & ML-DSA / X-Wing PQ Auth"
lane: "decentralization-and-protocols"
batch: "lane2-b061"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "nats"
  - "jetstream"
  - "post-quantum"
  - "ml-dsa"
  - "x-wing"
  - "adr-62"
  - "adr-63"
---

# NATS Server 2.15 (v2.15.4, Dec 2026) Refresh: ADR-62 Desired-State Metalayer, ADR-63 Backups & ML-DSA / X-Wing PQ Auth

## Executive Summary

**NATS Server `2.15`** (GA **September 17, 2026**, latest patch **`v2.15.4`** released **December 15, 2026**; `2.14` maintained, `2.12` EOL as of `v2.12.15` on Aug 12, 2026) transforms JetStream cluster operations and post-quantum identity management ([NATS Release Info](https://docs.nats.io/release-notes/), [NATS 2.15 Upgrade Guide](https://docs.nats.io/release-notes/upgrade-to-2.15), [nats-server Releases](https://github.com/nats-io/nats-server/releases)). This `r2` refresh updates our earlier `2.14`–`2.15.3` coverage ([NATS 2.14–2.15 Refresh](./nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026.md), [NATS 2.12 EOL & 2.15.3 Hardening](./nats-212-eol-2153-websocket-cves-and-jetstream-hardening-2026.md)) with the concrete `v2.15.4` post-quantum cryptography rollout (`#9004`), live feature-flag reloads (`#8999`), lock-free account connection accounting (`#8905`), and full **ADR-62 / ADR-63** operational guardrails.

## Headline Upgrades in NATS `2.15` -> `v2.15.4`

### 1. Post-Quantum Identity & Auth Callouts (`v2.15.4`, `#9004`)

Backed by `jwt/v2 v2.9.1` and `nkeys v0.5.1` (`#9020`), `v2.15.4` delivers end-to-end post-quantum authentication with zero-downtime migration ([nats-server Releases](https://github.com/nats-io/nats-server/releases)):

- **ML-DSA Signing**: In operator mode, **operator, account, and user JWTs** can be signed with **ML-DSA**, and both **clients and leafnodes** can authenticate using **ML-DSA NKeys**.
- **X-Wing Encrypted Auth Callouts**: External auth callout services support **ML-DSA signatures** and **X-Wing hybrid encryption**, with **dual-key support** so fleets can rotate gradually without breaking existing Ed25519 accounts.
- **Policy & Observability**: Accounts preserve their identity across key migration; `allowed_algorithms` enforces permitted crypto suites; `/varz` exposes `allowed_algorithms` and `key_algorithms`; `/idz` exposes `alt_ids`.

### 2. ADR-62 Desired-State Metalayer & Fleet Node Evacuation

`2.15` rewrites JetStream's metalayer around **desired-state reconciliation** (`ADR-62`) for scaling, moving, and adding/removing stream and consumer peers ([Upgrade to NATS 2.15](https://docs.nats.io/release-notes/upgrade-to-2.15)):

- **Bulk Node Evacuation**: New **evacuate endpoints** migrate stream and consumer assets off a target node cleanly before hardware or OS maintenance.
- **Cancelable Stream Moves**: Mid-flight cluster-to-cluster stream moves can be reliably aborted via **cancel stream move endpoints**.
- **Strict Upgrade/Downgrade Floor**: Operators **must upgrade from at least `v2.14.7`** (and never downgrade below `v2.14.7`) due to the metalayer state transition; reverting a stream/consumer to pre-2.15 metadata requires a no-op config update.

### 3. ADR-63 Stream Backup & Restore v2 + Safety Guardrails

- **CLI-Parseable & Memory-Stream Backups (`ADR-63`)**: Backup format v2 stores messages in a portable format inspectable by the NATS CLI rather than raw on-disk layout—unlocking **backup and restore for memory-based streams** ([Upgrade to NATS 2.15](https://docs.nats.io/release-notes/upgrade-to-2.15)).
- **Default Consumer Cap (`default_max_consumers: 1000`)**: Streams now default to 1,000 max consumers (configurable in `jetstream.limits.default_max_consumers`, or `-1` for unlimited).
- **Enforced Leafnode Isolation**: Isolation between leafnodes attached to different cluster nodes is now strictly enforced, cutting east-west protocol chatter on north-south edge fleets.
- **Zero-Restart Operations & Scalability (`v2.15.4`)**:
  - `#8999`: `nats-server` config reload now applies feature flags live—allowing operators to enable `js_ack_fc_v2` (which becomes default in `2.16`) without restarting brokers.
  - `#8905`: Account connection-count updates allow concurrent client connects/disconnects without holding an exclusive server lock.
  - `#9014`: Adds `ocsp.allowed_clockskew` (default `30s`) for OCSP staples across server, route, and gateway peers.

## Relevance to `Fleet`, `Super`, and `Launchpad`

- **Safe Rolling Maintenance (`Fleet` / Talos / XCP-ng)**: Pair `ADR-62` evacuate endpoints with Talos/Kubernetes node drains so JetStream streams shift cleanly before host reboots.
- **Gradual PQ Rollout (`Super` / `id`)**: Use `v2.15.4`'s dual-key ML-DSA + X-Wing auth callouts to bridge legacy Ed25519 leafnodes with post-quantum edge nodes without re-issuing account identities (see [NATS 2.15.4 Evacuate & PQ X-Wing Auth Callout Starter](./nats-215-4-adr62-evacuate-and-pq-xwing-auth-callout-for-fleet-starter.md)).
- **Upgrade Checklist**: Audit any `$JS.ACK.*` account import/export permissions ahead of the `2.16` `js_ack_fc_v2` default flip, and verify whether high-fanout streams exceed the new `1000` `default_max_consumers` limit.

## References

- [NATS Server Releases (`nats-io/nats-server`)](https://github.com/nats-io/nats-server/releases)
- [Upgrade to NATS 2.15 (NATS Docs)](https://docs.nats.io/release-notes/upgrade-to-2.15)
- [NATS Release Information & Lifecycle](https://docs.nats.io/release-notes/)
