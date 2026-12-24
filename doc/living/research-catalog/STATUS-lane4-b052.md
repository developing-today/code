# Research Library Status — Lane 4 Batch 052 (`databases-authz-infra`)

- **Lane**: `research-library-lane4` (`databases-authz-infra`)
- **Batch**: `lane4-b052`
- **Bundle**: `research-library-lane4-b052-v1`
- **Base SHA**: `8b56557b6a5f2ab76cb9c46a31cd38637637c59b`
- **Completed At**: `2026-12-23`
- **Next Refresh Target**: `2027-06-23`
- **Tracking**: `Refs #20785`

## Completed Items in This Batch

| Slug | Type | Status | Last Researched | Next Refresh | Related | Key Takeaways | Gaps / Follow-Ups |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `spicedb-v146-to-v156-and-operator-v127` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [SpiceDB](./databases-authz-infra/spicedb-v146-to-v156-2025-2026-composable-schemas-unified-storage-distributed-query-planner-operator-v127-and-materialize-ga-2026.md), [Starter](./databases-authz-infra/starter-spicedb-v156-composable-schemas-and-operator-v127-for-fleet-and-super-2026.md), [OpenFGA vs. SpiceDB](./databases-authz-infra/openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026.md) | `v1.48` Expiring Relationships & RAM guards; `v1.52` YAML validation & `zed v1.0.0`; `v1.53` experimental unified schema storage & distributed query planner; `v1.56.1` caveat security fix; `spicedb-operator v1.27` lower RAM + CockroachDB rangefeeds; Materialize GA (Sep 2026). | Track graduation of `--experimental-schema-mode` and distributed query planner out of experimental status. |
| `cedar-policy-v4-to-v412-cncf-sandbox` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [Cedar `v4.12`](./databases-authz-infra/cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md), [Starter](./databases-authz-infra/starter-cedar-v412-and-cedarling-wasm-android-agent-guardrails-for-id-and-launchpad-2026.md), [OPA `v1.23`](./databases-authz-infra/opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md) | CNCF Sandbox (Oct 2025), engine `v4.12.0` (pre-parsed `PolicySet`, batch template linking, partial eval), `SymCert` (2026 SMT soundness), Cedarling Wasm/Android/AuthZEN, and AI agent guardrails (NVIDIA OpenShell). | Prototype Cedar SMT CI check for `launchpad` agent tool policies. |
| `xcp-ng-83-lts-and-xostor-refresh` | Refresh (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [XCP-ng `8.3` LTS](./databases-authz-infra/xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md), [Starter](./databases-authz-infra/starter-xcp-ng-83-lts-vs-talos-kubevirt-and-incusos-linstor-for-threadripper-homelab-2026.md), [IncusOS vs. Talos/XCP-ng](./databases-authz-infra/incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md) | XCP-ng `8.3` became LTS (Jun 2025) with XO Lite, vTPM, 4Kn `largeblock`, and upgrade-safe multipath; however 2026 XOSTOR/DRBD panics (`#12309`) & May 2026 regressions favor Talos/IncusOS + LINSTOR for Threadripper homelab. | Monitor XCP-ng `9.0` Dom0 kernel modernization roadmap. |

## Newly Queued Items for Next Lane 4 Batch (`lane4-b053`)
- **CockroachDB `v25.x`–`v26.x` vs. Google Spanner (`2026`) Refresh** — multi-region Raft/Paxos trade-offs, rangefeeds for SpiceDB Watch API, and Spanner Graph / PostgreSQL dialect updates.
- **Kuzu / Ladybug / FalkorDB / SurrealDB `2.x`–`3.x` Embedded & Distributed Graph Databases (`2026`)** — evaluate embeddable Rust/C++ graph engines for `id` and `atlas` knowledge-graph queries.
- **Talos Linux `v1.11`–`v1.13` & Sidero Omni (`2026`) Refresh** — immutable Kubernetes OS upgrades, UKI/SecureBoot TPM sealing, and LINSTOR/DRBD system-extension lifecycle on bare-metal clusters.
