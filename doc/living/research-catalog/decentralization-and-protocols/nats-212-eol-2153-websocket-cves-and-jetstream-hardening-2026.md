# NATS Server 2.12 EOL, 2.15.3 & Pre-Auth WebSocket Security Hardening (Late 2026 Refresh)

- **Slug**: `nats-212-eol-2153-websocket-cves-and-jetstream-hardening-2026`
- **Category**: Messaging, Pub/Sub & Edge Synchronization
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [NATS WebSocket Hardening & JetStream ADR Adoption for Fleet Starter](./nats-websocket-hardening-and-jetstream-adr-adoption-for-fleet-starter.md)
  - [NATS Server 2.14–2.15 2026 Refresh](./nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By late **2026**, **NATS Server `2.12`** (originally released September 22, 2025) reached **End of Life** with its final release **`v2.12.15` on August 12, 2026**, while upstream NATS Server advanced to **`2.15.3`** ([NATS Server Release Notes](https://docs.nats.io/release-notes/), [Debian NATS Server Tracker](https://tracker.debian.org/nats-server)). Alongside JetStream API Level 2 capabilities introduced across `2.12+`—delayed message scheduling (`ADR-51`), atomic batch publishes (`ADR-50`), counter CRDTs (`ADR-49`), priority consumer groups (`ADR-42`), and trusted proxies (`ADR-55`)—2025–2026 exposed three high-impact security vulnerabilities (`CVE-2026-27571`, `CVE-2026-27889`, and `CVE-2025-30215`) targeting pre-authentication WebSocket listeners and multi-account JetStream `$JS.` management endpoints ([Debian NATS Server Tracker](https://tracker.debian.org/nats-server), [NATS Version & ADR Notes](https://wener.me/notes/queue/nats/version)).

## 2. Release Lifecycle & Critical 2025–2026 CVEs

| CVE / Milestone             | Scope & Impact                                                                                                                                                                                        | Fixed In / Status                                  | Source                                                                                                              |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| **`2.12` EOL (`v2.12.15`)** | Final `2.12.x` release shipped **August 12, 2026**; upstream reached **`2.15.3`** by late 2026                                                                                                        | Upgrade off `2.12.x` to supported `2.15.x` line    | [NATS Release Notes](https://docs.nats.io/release-notes/), [Debian Tracker](https://tracker.debian.org/nats-server) |
| **`CVE-2026-27571`**        | Pre-auth WebSocket compression bomb (negotiated before auth); unbounded decompression triggers server OOM kill                                                                                        | Fixed in `2.11.2` and `2.12.3` (and all `2.15.x`)  | [Debian Tracker](https://tracker.debian.org/nats-server)                                                            |
| **`CVE-2026-27889`**        | Pre-auth WebSocket frame missing sanity check triggering server panic (affects `>= 2.2.0`)                                                                                                            | Fixed in `2.11.14` and `2.12.5` (and all `2.15.x`) | [Debian Tracker](https://tracker.debian.org/nats-server)                                                            |
| **`CVE-2025-30215`**        | Missing access controls on certain `$JS.` management APIs let a user with JS admin perms in one account perform admin/destructive actions on other accounts' JS assets (no stream payload disclosure) | Fixed in `2.10.27` and `2.11.1`                    | [Debian Tracker](https://tracker.debian.org/nats-server)                                                            |

## 3. JetStream API Level 2 Capabilities (`2.12+` Baseline)

- **Delayed Message Scheduling (`ADR-51`)**: Native `Nats-Schedule` headers supporting `@at`, `@every`, and cron syntax plus `Nats-Schedule-TTL` allow server-side deferred delivery without external polling daemons ([NATS Version & ADR Notes](https://wener.me/notes/queue/nats/version)).
- **Atomic Batch Publishes (`ADR-50`)**: `Nats-Batch-Id`, `Nats-Batch-Sequence`, and `Nats-Batch-Commit` headers provide all-or-nothing multi-message writes into JetStream streams.
- **Counter CRDTs (`ADR-49`) & Priority Groups (`ADR-42`)**: `Nats-Incr` turns JetStream streams into distributed conflict-free counters, while priority groups let consumers drain high-priority queues before lower-priority traffic.
- **Operations & Throughput Defaults**: Trusted proxy support (`ADR-55`), mirror-to-stream promotion, asynchronous stream writes, and a **10× increase in default `max_buffered_msgs` to `100,000`** reduce backpressure stalls on bursty edge clusters ([NATS Version & ADR Notes](https://wener.me/notes/queue/nats/version)).

## 4. Operational Trade-Offs & Hardening Checklist

- **Pre-Auth WebSocket Surface**: Both `CVE-2026-27571` and `CVE-2026-27889` proved that exposing NATS WebSocket ports directly to untrusted networks carries pre-auth DoS risk (OOM/panic before JWT/NKey verification). Terminate TLS/WebSockets behind a rate-limiting edge proxy or disable WebSocket compression unless strictly needed, and enforce minimum server version `>= 2.15.3`.
- **Multi-Tenant Account Isolation**: `CVE-2025-30215` underscores why `$JS.API.>` management permissions should be tightly scoped to operator/admin accounts rather than granted to application credentials.
- **Upgrade Cadence**: NATS minor branches carry ~11-month support windows (`2.12`: Sep 22, 2025 → Aug 12, 2026), making automated Nix/container version pinning checks mandatory to avoid silently drifting onto EOL binaries.

## 5. Concrete Relevance to `developing-today/code` (`fleet`, `id` & Homelab)

- **Fleet Control Plane & Watchdogs**: `fleet` nodes and homelab clusters running NATS should pin `>= 2.15.3`, audit any exposed WebSocket listener configs, and gate JetStream `$JS.` management subjects strictly to system/operator accounts.
- **Replacing Custom Cron/Batch Glue**: `ADR-51` (`Nats-Schedule`) and `ADR-50` (atomic batch publish) eliminate bespoke retry/scheduler tables for `fleet` health watchdogs and `launchpad` job queues.

## 6. Verification & Epistemic Notes

- **Verified Facts**: `2.12` release date (Sep 22, 2025), `v2.12.15` EOL date (Aug 12, 2026), `2.15.3` upstream version, `CVE-2026-27571`, `CVE-2026-27889`, `CVE-2025-30215` exact fix versions and impact scopes, and JetStream API Level 2 ADRs (`ADR-42`, `ADR-49`, `ADR-50`, `ADR-51`, `ADR-55`, `max_buffered_msgs = 100,000`) are verified directly from NATS official release notes, Debian security tracker, and NATS version notes.
