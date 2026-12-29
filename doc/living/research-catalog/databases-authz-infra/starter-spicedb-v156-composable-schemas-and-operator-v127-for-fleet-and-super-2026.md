# Starter Draft: SpiceDB `v1.56` Composable Schemas & `spicedb-operator v1.27` for `fleet` and `super`

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`lane4-b052`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [SpiceDB `v1.46`–`v1.56` Deep Dive](./spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md)

## Goal

Stand up a declarative, CI-validated SpiceDB `v1.56.1+` deployment on Talos/Kubernetes using `spicedb-operator v1.27.0` and modular Composable Schemas for `id`, `fleet`, and `super`.

## Implementation Sketch

1. **Modular `.zed` Ownership**: Split `id`, `fleet`, and `super` authorization definitions into composable schema modules validated on every PR via `zed v1.0.0` YAML validation files (`v1.52+`).
2. **Operator & Datastore**: Deploy `spicedb-operator v1.27.0` with explicit secret references, `PodDisruptionBudget`, and CloudNativePG (homelab) or CockroachDB with rangefeeds enabled (`#413`) for Watch API consistency.
3. **Break-Glass Access**: Use `v1.48+` Expiring Relationships for time-bounded homelab/cluster admin grants.
