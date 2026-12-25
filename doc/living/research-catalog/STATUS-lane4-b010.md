# Research Library Lane 4 Status — Batch 010 (`b010`)

- **Lane**: Lane 4 — Databases, AuthZ & Infra
- **Batch ID**: `research-library-lane4-b010-v1`
- **Date**: 2026-12-21
- **Base Commit (`origin/main`)**: `90abe8b7df0e00df4df43ab217aefa03b857eddb`
- **Tracking Epic**: `#20785`
- **Verification**: Docs-only static audit (`compiled_by_producer: false`; 0 broken relative links against `origin/main` + batch, `git diff --cached --check`, `git apply --check`, `sha256sum -c`).

## Batch 010 Deliverables (7 Files)

| File                                                                                                                                 | Type               | Scope                                                                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------------------ | ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| [cockroachdb-multi-region-pebble-survival-goals.md](software-tools/cockroachdb-multi-region-pebble-survival-goals.md)                | New Deep Research  | CockroachDB Pebble KV, `ZONE` vs. `REGION` survival goals, `REGIONAL BY TABLE`/`BY ROW`/`GLOBAL`, `enforce_home_region`, and unique-index overhead. |
| [embedded-multi-model-graph-databases-cozodb-surrealdb.md](topics-concepts/embedded-multi-model-graph-databases-cozodb-surrealdb.md) | New Deep Research  | CozoDB (MPL-2.0 Datalog, inactive since Dec 2024) vs. SurrealDB (BUSL-1.1 multi-model + TiKV distributed backend) architecture & maintenance audit. |
| [graph-sharding-100m-to-1b.md](topics-concepts/graph-sharding-100m-to-1b.md)                                                         | Refreshed Baseline | Refreshed `origin/main` Active Baseline with super-node partitioning, sparse-matrix traversal cross-links, and shard-prefixed uniqueness notes.     |
| [falkordb-graphblas-sparse-matrix-graph-engine.md](software-tools/falkordb-graphblas-sparse-matrix-graph-engine.md)                  | New Starter Draft  | FalkorDB CSC sparse-matrix GraphBLAS engine over Valkey/Redis, super-node performance, and SSPLv1/AGPLv3 license trade-offs.                        |
| [google-zanzibar-zookie-leopard-new-enemy.md](topics-concepts/google-zanzibar-zookie-leopard-new-enemy.md)                           | New Starter Draft  | Zanzibar Zookie consistency tokens against the New Enemy problem, adaptive staleness bounds, and Leopard sub-ms nested-group index.                 |
| [talos-linux-immutable-mtls-grpc-security.md](software-tools/talos-linux-immutable-mtls-grpc-security.md)                            | New Starter Draft  | Talos Linux MPL-2.0 read-only OS (`<50` binaries, no SSH/shell), mTLS gRPC API, atomic upgrades, and schematic SBOM/VEX ecosystem.                  |
| `doc/living/research-catalog/STATUS-lane4-b010.md`                                                                                   | Batch Status       | This Lane 4 `b010` manifest and handoff tracker.                                                                                                    |

## Next Suggested Lane 4 Targets (`b011`)

- Deepen `google-zanzibar-zookie-leopard-new-enemy.md` with SpiceDB/OpenFGA ZedToken implementations and causal-token design for `id` / Fleet.
- Deepen `falkordb-graphblas-sparse-matrix-graph-engine.md` alongside ISO GQL (ISO/IEC 39075) and Memgraph / Kuzu embedded graph trade-offs.
- Research ElectricSQL / Zero / PowerSync local-first PostgreSQL sync engines for hybrid offline-first apps.
