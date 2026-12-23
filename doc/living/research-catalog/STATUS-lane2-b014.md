# Research Library Status — Lane 2 Batch 014 (`decentralization-and-protocols`)

- **Series ID**: `research-library-lane2-b014-v1`
- **Date**: 2026-12-21
- **Tracking**: Refs #20785
- **Base Commit**: `6e795ff468d271d929370cff82a39ce47f266e6e`

## Batch 014 Deliverables (7 Files, 100% File-Disjoint)

### Deep Research (`r2`)

1. `doc/living/research-catalog/protocols-standards/willow-meadowcap-meadowsync-protocol-suite.md` — Willow 3D `(subspace, path, timestamp)` mutable data model, true prefix pruning, Confidential Sync 3D range-based set reconciliation, and trade-offs vs. append-only logs.
2. `doc/living/research-catalog/software-tools/nats-jetstream-leaf-nodes-edge-messaging.md` — NATS 4-port topology (`4222`/`6222`/`7222`/`7422`), super-cluster geo-affinity pitfalls, outbound-only leaf nodes with isolated JetStream domains, and `HttpOnly` `jwt_cookie` WebSocket auth.
3. `doc/living/research-catalog/protocols-standards/blake3-bao-verified-streaming-content-addressing.md` — BLAKE3 1,024-byte Merkle trees, `bao-tree` v0.16.1 chunk groups & range-set queries, `iroh-blobs` 16 KiB inline/outboard/bitfield design, and verified IPLD-to-BLAKE3 DAG bridging.

### Newly Queued Starter Drafts (`r1`)

4. `doc/living/research-catalog/protocols-standards/p2panda-bamboo-log-sync-capabilities.md` — p2panda modular Rust crates (`p2panda-net`, `p2panda-encryption`, `p2panda-auth` Access Control CRDT).
5. `doc/living/research-catalog/protocols-standards/iroh-blobs-gossip-docs-protocol-stack.md` — Iroh modular protocol stack (`iroh-blobs`, `iroh-gossip`, `iroh-docs`) and ALPN multiplexing.
6. `doc/living/research-catalog/protocols-standards/nats-nkeys-decentralized-jwt-auth.md` — NATS Ed25519 NKeys, Operator→Account→User JWT chain, scoped signing keys, and ADR-26 Auth Callout.

### Tracker

7. `doc/living/research-catalog/STATUS-lane2-b014.md` — This batch status tracker.

## Next Queue Candidates (Lane 2 Batch 015+)

- Promote `p2panda-bamboo-log-sync-capabilities.md`, `iroh-blobs-gossip-docs-protocol-stack.md`, and `nats-nkeys-decentralized-jwt-auth.md` from `r1` → `r2`.
- Evaluate Automerge 3.x / Loro 1.x columnar storage & Wasm bundle benchmarks and Veilid / Reticulum resilient mesh transports.
