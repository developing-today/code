# NATS Server `2.14`–`2.15` (`2026`) Refresh: Fast Batch Publish, Server Scheduling, Leafnode Hot-Reload, Safe Stream Moves & Post-Quantum ML-DSA

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b049`)
- **Status**: `r2` (Deep Research Refresh — extends `nats-211-and-212`)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [NATS 2.11 & 2.12 JetStream Deep Dive (Prior Baseline)](./nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md)
  - [Eclipse Zenoh SHM & QUIC vs. NATS for `fleet` and Homelab](./eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md)
  - [UCAN 1.0 Delegation vs. Meadowcap & NATS JWT](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)
  - [Starter: NATS `2.15` Post-Quantum ML-DSA NKeys & Leafnode Hot-Reload for `fleet` and `super`](./starter-nats-215-pq-mldsa-nkeys-and-leafnode-hot-reload-for-fleet-and-super-2026.md)

## 1. What Changed Since Our `2.11`–`2.12` Baseline

NATS skipped `2.13` entirely ([NATS Release Information](https://docs.nats.io/release-notes/)), shipping **`2.14.0`** on April 30, 2026 (feature train: Fast Batch Publish, ADR-51 built-in scheduling/downsampling, BYO stream-source consumers, Consumer Reset API, Leafnode remote config hot-reload) and **`2.15.0`** on September 17, 2026 through **`2.15.4`** in December 2026 (reliability + operations train: desired-state stream scaling/moving/peer-removal, `sync: always` performance gains, and post-quantum ML-DSA/X-Wing auth support).

Crucially for operations planning, NATS announced on December 15, 2026 that **beginning January 15, 2027, patch releases will only be published for the current minor version (`N`)** with a 30-day overlap window for `N-1` after a new minor release ([NATS Blog](https://nats.io/blog/)).

## 2. NATS `2.14` Deep Dive (JetStream API Level 4)

- **Fast Batch Publish + EOB**: Succeeds async publish by allowing hundreds of concurrent flow-controlled publishers into the same stream at high aggregate throughput. Combined with End-of-Batch (`EOB`) commit without persisting the final sentinel message, publishers can atomically commit streams of unknown upfront length ([NATS 2.14 Release Blog](https://nats.io/blog/nats-server-2.14-release/)).
- **Built-In Server Scheduling & Downsampling (ADR-51)**: Moves 6-field cron (with seconds) and `@every` (>= 1s) schedules plus periodic downsampling into the server (e.g., publishing the latest sensor sample every 5 minutes to a cloud stream instead of shipping every raw event).
  - _Operational constraints_ ([NATS 2.14 operator analysis](https://ttlab.hopto.org/blog/2026-07-17-nats-server-2-14-fast-batch-publish?lang=en)): Each schedule requires a unique subject (routed via `Nats-Schedule-Target`); `Nats-Schedule-Time-Zone` requires current host `tzdata` (fixed offsets like `+02:00` are rejected); DST transitions can skip or double-fire; missed schedules during downtime fire immediately upon recovery unless bounded with `Nats-TTL`; `Discard New` is unsupported on scheduled streams.
- **Leafnode Remote Config Hot-Reload**: Leafnode remotes can now be added or removed via config reload without restarting the server—a major operational win for dynamic hub-and-spoke edge/homelab topologies ([NATS 2.14 Release Blog](https://nats.io/blog/nats-server-2.14-release/)).
- **BYO Consumer Sourcing/Mirroring & Consumer Reset API**: Operators can pre-create sourcing/mirroring consumers with locked settings, and reset existing consumers to sequence `N` without destroying ACLs or names. Read-only info/list queries now run in a separate lower-priority queue so dashboard polling does not starve mutations.
- **JetStream API Level Gating**: `2.11` = level 1, `2.12.0` = level 2, `2.12.5` (Mar 2026) = level 3, `2.14.0` = level 4.

## 3. NATS `2.15` (`2.15.0`–`2.15.4`) Deep Dive: Reliability & Post-Quantum Auth

- **Desired-State Stream Moves, Scaling & Peer Removal**: Reworked stream scaling, relocation, and peer removal around desired-state reconciliation, alongside improved stream backups, source-recreate detection, and higher throughput for replicated streams with `sync: always` ([NATS 2.15 Release](https://nats.io/blog/), [Synadia Safe Stream Moves](https://www.synadia.com/blog/how-we-move-streams-safely-nats-2-15-desired-state-reconciliation)).
- **Post-Quantum Cryptography (`#9004`)**: [nats-server Releases](https://github.com/nats-io/nats-server/releases) adds **ML-DSA** signing for operator, account, and user JWTs, **ML-DSA NKeys** for client and leafnode authentication, and **ML-DSA + X-Wing** encryption for auth callouts—with dual-key support (`allowed_algorithms`, `varz` `key_algorithms`, `idz` `alt_ids`) for zero-downtime migration while preserving account identities.
- **Concurrency & OCSP Hardening**: Concurrent account connect/disconnect without an exclusive server lock (`#8905`), consumer lookups decoupled from stream storage I/O (`#8939`), bulk per-subject count updates during filestore expiration/compaction (`#8950`), `js_ack_fc_v2` feature-flag hot-reload (`#8999`), and `ocsp.allowed_clockskew` (default 30s, `#9014`) fixing OCSP reload deadlocks (`#9015`).
- **Security Patching & Client Hardening**: Earlier `2.11.x`/`2.12.x` builds prior to `2.11.15`/`2.12.6` had a `Nats-Request-Info` header identity vulnerability ([IBM Security Bulletin](https://www.ibm.com/support/pages/security-bulletin-astronomer-ibm-has-several-vulnerabilities-due-open-source-software-1)). In parallel, [`nats.js`](https://github.com/nats-io/nats.js/releases) hardened TLS upgrades against downgrade/pre-TLS buffer injection (`#503`, `#504`) and fixed IP-based TLS hostname verification (`#505`, `#517`).

## 4. Failure Modes & Upgrade Risks

- **Rolling Upgrade Log Noise**: Upgrading clusters may log `DirResolver - Merging resulted in error: key to merge is not a valid public account key` on older peers rejecting deletion tombstones from upgraded peers (documented as normal during rolling upgrades in [nats-server Releases](https://github.com/nats-io/nats-server/releases)).
- **Shortened Patch Window (Jan 15, 2027)**: Staying on `2.14` after `2.16.0` ships will leave only a 30-day patch grace period; clusters must plan regular minor upgrades on a calendar cadence.
- **ADR-51 Schedule Misuse**: Server schedules do not track execution history, retries, or overlap prevention—consumers still own idempotency and failure policy.

## 5. Concrete Relevance to `developing-today/code`

- **`fleet` & Homelab Leafnodes**: Dynamic leafnode remote hot-reload (`2.14+`) lets `fleet` nodes join/leave homelab or cloud hubs via declarative Nix/config reloads without dropping active JetStream sessions.
- **`super` & `id` Control Planes**: Post-quantum ML-DSA NKeys + X-Wing auth callouts (`2.15+`) allow gradual dual-key PQ migration without rotating account IDs, while ADR-51 downsampling cuts cloud egress from telemetry streams.
- **Agent Orchestration**: The [Cordum NATS pattern](https://nats.io/blog/) (separating policy/approval control planes from NATS job routing between gateways, schedulers, and workers) aligns directly with `launchpad` approval-gated task dispatch.

## 6. Verification & Epistemic Status

- **Verified facts**: `2.13` skip, `2.14.0` (Apr 30, 2026) and `2.15.0` (Sep 17, 2026) dates, Jan 15, 2027 `N`-only patch policy ([NATS Docs](https://docs.nats.io/release-notes/), [NATS Blog](https://nats.io/blog/)), `2.14` features ([NATS 2.14 Blog](https://nats.io/blog/nats-server-2.14-release/)), `2.15` PQ ML-DSA/X-Wing `#9004` & lock/OCSP fixes ([nats-server Releases](https://github.com/nats-io/nats-server/releases)), `2.15.4` release ([Homebrew](https://formulae.brew.sh/formula/)), and `nats.js` TLS hardening ([nats.js Releases](https://github.com/nats-io/nats.js/releases)).
