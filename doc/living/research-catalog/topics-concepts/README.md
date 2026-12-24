---
created: 2026-12-20
last-modified: 2026-12-23
revision: 3
---

# Topics & Concepts

| Entry                                                                      | Status            | Summary                                                                | Tracking                     |
| -------------------------------------------------------------------------- | ----------------- | ---------------------------------------------------------------------- | ---------------------------- |
| [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md)     | `Active Baseline` | High-speed multi-attempt and multi-player stacked replay visualization | `#28438`                     |
| [`multi-transport-carriers.md`](multi-transport-carriers.md)               | `Active Baseline` | Protocol-agnostic carrier adapters with asymmetric paths               | `#13926`, `#13929`           |
| [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md) | `Active Baseline` | Cryptographic score/run attestation and offline `*` provenance flags   | `#28444`, `#27665`           |
| [`graph-sharding-100m-to-1b.md`](graph-sharding-100m-to-1b.md)             | `Active Baseline` | Vertical SQLite optimization vs horizontal shard partitioning          | `#27667`, `#28168`, `#28444` |
| [`version-algebra-git-tags.md`](version-algebra-git-tags.md)               | `Active Baseline` | Semver derivation over repo, unit, and build-feature tag domains       | `#25896`, `#25899`, `#25900` |
| [`crdts-vs-operational-transform.md`](crdts-vs-operational-transform.md)   | `Starter Draft`   | P2P algebraic convergence vs authoritative server-sequenced OT         | `#28668`, `#28659`, `#28444` |
| [`zkvm-lockstep-replay-formats.md`](zkvm-lockstep-replay-formats.md)       | `Starter Draft`   | Re-execution of pure input transcripts vs succinct ZK execution proofs | `#28669`, `#28659`, `#28438` |
| [`ecs-archetype-rollback.md`](ecs-archetype-rollback.md)                   | `Starter Draft`   | SoA archetype snapshots and rollback netcode for deterministic replay  | `#29321`, `#28659`, `#28438` |
| [`content-addressed-bao-merkle.md`](content-addressed-bao-merkle.md)       | `Starter Draft`   | BLAKE3/Bao verified streaming and O(log N) byte-range integrity proofs | `#29321`, `#28659`, `#28444` |

## Change log

- r1 (2026-12-20): Initial category index with 5 topic entries.
- r2 (2026-12-20): Added 2 Wave 5 Pass 1 starter drafts (`crdts-vs-operational-transform`, `zkvm-lockstep-replay-formats`).
- r3 (2026-12-23): Added 2 Pass 3 starter drafts (`ecs-archetype-rollback`, `content-addressed-bao-merkle`) under `#29321`.
