# NATS CNCF Graduation (Nov 2026), JetStream `2.12+` Primitives (Atomic Batch, CRDT Counters, Delayed Scheduling), and 2026 Pre-Auth WebSocket/Leafnode CVEs for `Fleet` & `Super` (2026)

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`lane2-b078`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `Fleet`, `Super`, `id`, `Launchpad`, Talos/Nix Homelab
- **Related catalog notes**:
  - [NATS Server `2.14`–`2.15` (Late 2026): JetStream Raft Quorum Hardening, Consumer Snapshots, and Upgrade Gates](./nats-server-214-to-215-late-2026-jetstream-raft-quorum-hardening-consumer-snapshots-and-upgrade-gates-2026.md)
  - [NATS `2.15` PQ ML-DSA NKeys and Leafnode Hot Reload for `Fleet` and `Super` (Starter)](./starter-nats-215-pq-mldsa-nkeys-and-leafnode-hot-reload-for-fleet-and-super-2026.md)
  - [NATS WebSocket Hardening and JetStream ADR Adoption for `Fleet` (Starter)](./nats-websocket-hardening-and-jetstream-adr-adoption-for-fleet-starter.md)
  - [UCAN `1.0` Delegation vs. Meadowcap and NATS JWT for `id` and `Fleet`](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)
  - [Rust `libp2p` `0.57` vs. Iroh `1.0` Transport Decision for `id` and `Fleet`](./rust-libp2p-057-vs-iroh-10-transport-decision-for-id-and-fleet.md)

## Executive Summary

Between April 2025 and December 2026, **NATS** resolved its single biggest adoption risk (governance/licensing) while shipping major JetStream primitives and patching a cluster of pre-authentication WebSocket and Leafnode DoS vulnerabilities:

1. **CNCF Graduation (Nov 2026) & Apache-2.0 Governance Resolution**: Following the April 2025 Synadia/CNCF dispute over potential BSL licensing and project departure ([Synadia Blog, Apr 25, 2025](https://www.synadia.com/blog/synadia-response-to-cncf)), CNCF and Synadia agreed in May 2025 to keep NATS in the CNCF under **Apache-2.0**, with Synadia assigning its two NATS trademark registrations to the Linux Foundation — culminating in **NATS graduating from CNCF in November 2026** ([FAUN 2026 Comparison](https://faun.dev/toolbox/lavinmq-vs-nats/)).
2. **JetStream `2.11`–`2.12+` Capabilities**: NATS added **Pull Consumer Priority Groups**, **Consumer Pause**, and **Stream Multi-Get** (`2.11+`), followed in `2.12+` by **Atomic Batch Publishing**, **Distributed Counter CRDTs**, **Delayed Message Scheduling**, and **Prioritized Pull Consumer Policy** ([NATS/JetStream Field Notes, Apr 2026](https://medium.com/@jainal/i-replaced-kafka-redis-and-rabbitmq-with-one-tool-heres-what-i-learned-b9f0b5ca94ed)).
3. **Critical 2026 Operational & Security Floors (`v2.12.5` -> `v2.14.9` / `v2.15.2`)**:
   - **Pre-auth WebSocket compression-bomb DoS (`CVE-2026-27571` / `GHSA-qrvq-68c2-7grw`)**: Unbounded decompression before authentication could OOM-kill `nats-server`; fixed in `v2.11.12` and `v2.12.3` ([NPMscan Advisory](https://npmscan.io/vuln/GHSA-qrvq-68c2-7grw)).
   - **Leafnode & WebSocket CVEs (`CVE-2026-29785`, `CVE-2026-27889`)**: Fixed in `v2.12.5` alongside WebSocket Origin scheme validation, 64-bit payload length panic fixes, and buffer reuse ([`nats-server v2.12.5` Release Notes](https://newreleases.io/project/github/nats-io/nats-server/release/v2.12.5)).
   - **Pre-auth Leafnode `INFO` DoS (`CVE-2026-58250`, Dec 9, 2026)**: Repeated pre-authentication leafnode `INFO` messages can trigger DoS ([NPMscan Advisory Listing](https://npmscan.io/vuln/GHSA-qrvq-68c2-7grw)).
   - **`v2.12.5` Clustered Consumer-Loss Regression**: `v2.12.5` introduced async metalayer snapshots (`#7827`, `#7846`) with a regression where clustered stream updates could lose consumers unless mitigated with `meta_compact_sync: true` in `jetstream {}` (fixed in `v2.12.6`, superseded by `v2.14.9` and `v2.15.2`).

## 1. JetStream `2.12+` Primitives vs. Kafka & AMQP Brokers

| Capability                               | NATS JetStream (`2.12+` / `2.15.x`)                                                                | Trade-Off vs. Kafka / LavinMQ (AMQP)                                                                                                                                                                       |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Atomic Batch Publishing (`2.12+`)**    | Publishes a multi-message batch atomically into a stream.                                          | Closes a major gap vs. Kafka, though still not full multi-topic distributed Kafka transactions.                                                                                                            |
| **Distributed Counter CRDT (`2.12+`)**   | Native replicated counter primitive inside JetStream without external Redis/DynamoDB coordination. | Eliminates sidecar Redis counters for rate-limiting, quotas, and `Fleet` telemetry rollups.                                                                                                                |
| **Delayed Message Scheduling (`2.12+`)** | Native scheduled/delayed delivery without custom timer loops.                                      | Previously a key reason teams kept RabbitMQ/LavinMQ delayed exchanges alongside NATS.                                                                                                                      |
| **Protocol Portability**                 | Proprietary NATS wire protocol (+ MQTT and WebSocket frontends; no AMQP/STOMP).                    | Single static Go binary with built-in NKeys/JWT/mTLS/auth-callout multi-tenancy, but migrating off NATS requires rewriting client messaging code ([FAUN 2026](https://faun.dev/toolbox/lavinmq-vs-nats/)). |

## 2. Concrete Relevance to `Fleet`, `Super`, `id`, and Homelab

1. **Green-light Apache-2.0 NATS for `Fleet` & `Super` control planes**: The May 2025 Linux Foundation trademark transfer and November 2026 CNCF graduation eliminate the 2025 BSL relicensing overhang for long-term `developing-today/code` infrastructure.
2. **Enforce strict WebSocket/Leafnode security floors in NixOS/Talos**: Never expose NATS WebSocket or Leafnode ports directly to untrusted networks on pre-`v2.12.5` (or unpatched pre-Dec-2026 `CVE-2026-58250`) builds; disable WebSocket compression if untrusted clients connect, pin `nats-server >= v2.15.2` (or latest patched `v2.14.9+`), and avoid `v2.12.5` without `meta_compact_sync: true`.
3. **Collapse Redis/timer sidecars into JetStream `2.12+`**: Use JetStream's **Distributed Counter CRDT** and **Delayed Message Scheduling** for `Fleet` job backoff, quota accounting, and `Super` agent orchestration rather than running separate Redis + scheduler services.

## References

1. [Synadia Blog — _Looking Ahead with Clarity and Purpose for NATS.io_ (Apr 25, 2025)](https://www.synadia.com/blog/synadia-response-to-cncf)
2. [FAUN — _LavinMQ vs NATS (2026): May 2025 CNCF/Synadia Apache-2.0 & Trademark Agreement and Nov 2026 CNCF Graduation_](https://faun.dev/toolbox/lavinmq-vs-nats/)
3. [NewReleases — `nats-io/nats-server v2.12.5` (`CVE-2026-29785`, `CVE-2026-27889`, `meta_compact_sync: true` Warning, `v2.15.2` / `v2.14.9` Latest Lines)](https://newreleases.io/project/github/nats-io/nats-server/release/v2.12.5)
4. [NPMscan — `CVE-2026-27571` (`GHSA-qrvq-68c2-7grw`, Pre-Auth WebSocket Compression Bomb) & `CVE-2026-58250` (Dec 9, 2026 Pre-Auth Leafnode `INFO` DoS)](https://npmscan.io/vuln/GHSA-qrvq-68c2-7grw)
5. [Medium — _NATS 2.11–2.12+ JetStream Primitives: Atomic Batch Publishing, Distributed Counter CRDT, Delayed Scheduling & Priority Groups_ (Apr 6, 2026)](https://medium.com/@jainal/i-replaced-kafka-redis-and-rabbitmq-with-one-tool-heres-what-i-learned-b9f0b5ca94ed)
