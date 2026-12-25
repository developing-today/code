# NATS Server `v2.14` → `v2.15` (May–Dec 2026): Fast Batch Publish, Desired-State Stream Reconciliation, Raft/Snapshot Hardening, and 2026 CVE Floor for `Fleet` & `Super`

- **Catalog Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Batch / Series**: `lane2-b072` (`research-library-lane2-b072-v1`)
- **Last Verified**: 2026-12-24
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Open Source Insights (`deps.dev`) `github.com/nats-io/nats-server/v2` release timeline (`v2.14.1`–`v2.15.2`)](https://deps.dev/go/github.com%2Fnats-io%2Fnats-server%2Fv2/v2.14.6)
  - [Synadia Blog — NATS Server 2.15: How we scale and move streams safely (desired-state reconciliation, Nov 9, 2026)](https://www.synadia.com/blog/how-we-move-streams-safely-nats-2-15-desired-state-reconciliation)
  - [`pkg.go.dev` `nats-server/v2/server` API symbols (`BatchFlowAck` in `v2.14.0`, `RestoreStreamV2` in `v2.15.0`)](https://pkg.go.dev/github.com/nats-io/nats-server/v2/server)
  - [NATS Server `#8745` — First stream create race after account JWT push on `v2.15.0`/`v2.15.1` (Oct 9, 2026)](https://github.com/nats-io/nats-server/issues/8745)
  - [Reposen Runtime Stability Digest (`v2.15.4-RC.2`, Dec 23, 2026)](https://reposen.se/cortex/2026-12-23/runtime-stability-updates)
  - [SentinelOne CVE-2026-58252 (`GHSA-wh7g-5m82-pmhr`) — NATS Server wildcard deny-rule auth bypass (Jul 9, 2026)](https://www.sentinelone.com/vulnerability-database/cve-2026-58252/)
  - [Casco CVE-2026-58208 — MQTT-over-WebSocket crash on WebSocket-only JetStream servers (Jul 8, 2026)](https://casco.com/cve/CVE-2026-58208)
  - [NVD NATS Server 2026 vulnerability records (`CVE-2026-58251`, `CVE-2026-33223`, `CVE-2026-33219`)](https://nvd.nist.gov/vuln/search?resultType=records&cpeFilterMode=cpe&cpeName=cpe:2.3:a:linuxfoundation:nats-server:2.10.23:rc6:*:*:*:*:*:* )
  - [NATS Server `2.14` Deep Dive (Apr 30, 2026 release & `2.13.x` skip analysis)](https://ttlab.hopto.org/blog/2026-07-17-nats-server-2-14-fast-batch-publish?lang=en)

## Executive Summary

Since our previous coverage of [NATS `2.11` and `2.12`](./nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md), NATS Server skipped `2.13.x` and shipped two major minor lines in 2026: **`v2.14.0`** (April 30, 2026, maintained through `v2.14.10` on November 11, 2026) and **`v2.15.0`** (September 17, 2026, through `v2.15.2` on October 26, 2026 and **`v2.15.4-RC.2`** on December 23, 2026).

Together, `2.14` and `2.15` advance JetStream from a basic replicated log into a self-reconciling, high-throughput control-plane substrate—introducing **Fast Batch Publish** (`BatchFlowAck`), **desired-state stream reconciliation** for safe stream moves/scaling, **`RestoreStreamV2`**, and late-2026 fixes eliminating **JetStream lock contention during remote account/consumer updates** (preventing route stalls and Raft quorum loss) plus **consumer snapshot lifecycle hardening** across shutdown and leadership transitions. At the same time, 2026 brought a mandatory **security patch floor** (`>= v2.14.3` or `>= v2.15.x`, and `>= v2.12.12` on the legacy line) and a newly documented **multi-tenant JWT provisioning race (`#8745`)** directly relevant to `Fleet` and `Super`.

## 1. Release Progression & Key Capabilities (`2.14` → `2.15`)

| Version Line | Release Window | Key Verified Capabilities & Operational Changes |
| --- | --- | --- |
| **`v2.14.0` – `v2.14.10`** | Apr 30 – Nov 11, 2026 | Skipped `v2.13.x` (planned from start of cycle; ~1-month delay attributed to increased AI security review/disclosure volume). Added **Fast Batch Publish** (`BatchFlowAck`, stream-level batch publishing config) complementing [2.12 atomic batching](./nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super.md), built-in server scheduling, and critical July 2026 security patches (`v2.14.3` floor). |
| **`v2.15.0` – `v2.15.2`** | Sep 17 – Oct 26, 2026 | Introduced **desired-state stream reconciliation** for safe stream scaling and placement moves ([Synadia Nov 9, 2026](https://www.synadia.com/blog/how-we-move-streams-safely-nats-2-15-desired-state-reconciliation)) and **`(*Account).RestoreStreamV2`** (`pkg.go.dev`). |
| **`v2.15.4-RC.2`** | Dec 23, 2026 (RC) | Eliminated JetStream lock contention during remote account and consumer updates (mitigating route stalls and Raft quorum loss) and hardened consumer snapshot lifecycles across shutdown and leadership transitions to prevent `store is closed` errors and lost updates. |

## 2. 2026 Security Floor & Failure Modes to Audit

Before deploying or upgrading NATS for `Fleet`, `Super`, or homelab leaf-node topologies (compare [Zenoh vs. NATS](./eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md) and [Iroh `1.5`–`1.7` PQ relays](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)), enforce these verified floors and guardrails:

| Advisory / Issue | Affected Scope & Fixed Version | Failure Mode & Concrete Mitigation |
| --- | --- | --- |
| **`CVE-2026-58252`** (`GHSA-wh7g-5m82-pmhr`) | Fixed in `v2.11.16`, `v2.12.7`, **`v2.14.0`** | Authenticated users could receive messages on wildcard-denied subjects (`foo.*` / `foo.>`). Upgrade above floor and rotate credentials for accounts relying on deny rules for tenant isolation. |
| **`CVE-2026-58208`** | `>= 2.14.0-RC.1, < 2.14.3`; `< 2.12.12` | MQTT-over-WebSocket path could crash WebSocket-only JetStream servers even when MQTT was not enabled. Minimum safe `2.14` patch is **`v2.14.3+`** (or **`v2.15.x`**). |
| **Leafnode Trace & `$MQTT.>` ACL Fixes** | Fixed in **`v2.14.3`** / `v2.12.8` & `v2.12.12` | Message trace destination checks were inconsistently enforced on leafnode connections (`< 2.14.3`/`2.12.8`), and authenticated MQTT clients could subscribe to internal `$MQTT.>` (`< 2.14.3`/`2.12.12`). |
| **JetStream Restore & Pre-Auth Leafnode Crashes** (`CVE-2026-33223`, `CVE-2026-33219`) | Fixed in `v2.11.15`, `v2.12.6` (carried into `2.14+`) | JetStream restore API could target unintended stream names; malformed pre-auth leafnode traffic could crash the server. Keep leafnode ports private/mTLS-gated. |
| **Multi-Tenant Account JWT Provisioning Race (`#8745`)** | Observed on `v2.15.0` (108/2,400 fails) & `v2.15.1` (25/600 fails) | Pushing a new account JWT via `$SYS.REQ.CLAIMS.UPDATE` and immediately creating streams from a single node races `EnableJetStream`'s directory writability check (`MkdirAll`/`RemoveAll`) against stream directory creation. **Workaround**: connect an account user to every cluster node (or serialize a warmup check) before issuing initial stream creates—0/3,000 failures verified in the upstream repro. |

## 3. Concrete Relevance to `Fleet`, `Super`, and `id`

1. **Pin Minimum Production Floor to `v2.15.2+` (Tracking `v2.15.4` GA)**: Do not deploy `v2.14.0`–`v2.14.2` or unpatched `v2.12.x` in any WebSocket- or leafnode-enabled cluster. Once `v2.15.4` graduates from `RC.2`, adopt it for the JetStream remote-account lock-contention and consumer-snapshot fixes.
2. **Harden Multi-Tenant Account Onboarding**: Any `Fleet` or `Super` control plane that dynamically pushes NATS account JWTs and immediately provisions JetStream streams or [KV leased locks](./nats-211-kv-leased-locks-and-presence-for-fleet-and-super.md) must implement the `#8745` per-node warmup handshake (or retry idempotent initial stream creation) until the upstream scratch-path fix lands.
3. **Adopt Desired-State Stream Reconciliation for Homelab/Cluster Rebalancing**: Use `v2.15` desired-state stream placement moves instead of manual stream-mirror/delete scripts when draining Threadripper/Talos nodes or shifting JetStream replicas across regions.
4. **Separate Edge Mesh from Control-Plane Messaging**: Keep NATS `2.15` + JetStream as the authoritative server/cluster control plane and durable queue, while using [Iroh `1.7`](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md) for direct peer-to-peer NAT-traversed device sync where leafnode TCP/TLS ports shouldn't be exposed to untrusted clients.
