# Research Library Status — Lane 4 Batch `b061`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b061`
- **Bundle**: `research-library-lane4-b061-v1`
- **Base Commit**: `49f35ff3fe47bce8bc7d499f505091429468d3d7`
- **Completed At**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Batch Items

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026` | Zanzibar ReBAC & AuthZEN | `databases-authz-infra` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `openfga-modular-models-oidc-gate-and-authzen-audit-for-fleet-starter`, `openfga-cncf-incubating-2025-2026-zanzibar-rebac-authzen-standard-rust-sdk-roadmap-and-spicedb-comparison-2026`, `spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026` | `Refs #20785` | OpenFGA fixed `CVE-2026-55689` (OIDC `aud` bypass) & `CVE-2026-55170` (MySQL case sensitivity), added typed query AST + SQLite `Querier`, `1.15.0` `ListObjects` pruning, `fga.mod` modular models, and experimental AuthZEN 1.0 (no Contextual Tuples) | Benchmark SQLite `Querier` & `1.15.0` pruning on `fleet` schema |
| `kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026` | Kubernetes DRA & GPU Infra | `databases-authz-infra` | `r2` (complete) | `2026-12-24` | `2027-06-24` | `kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter`, `kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026`, `kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads-starter` | `Refs #20785` | K8s v1.36 graduated DRA Prioritized Lists to Stable; Extended Resources, Partitionable GPUs, Device Taints, Binding Conditions & Resource Health Status to Beta; `PodGroup` workload claims to Alpha | Verify Talos 1.14+ NVIDIA/AMD DRA driver compatibility for device taints |
| `spanner-graph-vector-knn-ann-and-querydata-gql-2026-refresh` | Multi-Shard Graph & Vector | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `spanner-graph-node-vs-edge-vector-search-for-atlas-starter`, `google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026`, `spanner-graph-algorithms-data-boost-gql-and-cockroachdb-dec-2026-lts-refresh-2026` | `Refs #20785` | Nov 18, 2026 added `QueryData` NL-to-GQL; vector search supports KNN on nodes+edges (`EUCLIDEAN_DISTANCE`/`DOT_PRODUCT`) but restricts ANN indexes (`APPROX_DOT_PRODUCT`) strictly to node tables | Benchmark reified edge-nodes vs edge KNN on 1M-edge `atlas` test graph |
| `openfga-modular-models-oidc-gate-and-authzen-audit-for-fleet-starter` | ReBAC Schema Governance | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026`, `spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026` | `Refs #20785` | Starter spec for `fga.mod` `CODEOWNERS` layout + OIDC `aud` startup gate + AuthZEN gap boundary | Pending `fga.mod` CI prototype |
| `kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter` | Homelab GPU Operations | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026`, `kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026` | `Refs #20785` | Starter spec for DRA Device Taints + Prioritized Lists on Talos Threadripper homelab | Pending Talos DRA driver validation |
| `spanner-graph-node-vs-edge-vector-search-for-atlas-starter` | GraphRAG Schema Modeling | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `spanner-graph-vector-knn-ann-and-querydata-gql-2026-refresh`, `google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026` | `Refs #20785` | Starter spec for reifying embedding-bearing edges into nodes for Spanner ANN compatibility | Pending 1M-edge synthetic benchmark |

## Newly Queued Next-Batch Candidates (Lane 4)

1. `openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026` — Deep comparison of OpenFGA `v2` graph resolution vs. SpiceDB's distributed query planner.
2. `kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026` — Alpha `PodGroup` `ResourceClaim` integration with Kueue for multi-node AI/ML jobs.
3. `drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026` — DRBD 9.3.x quorum & NVMe/TCP vs. LINSTOR over 10GbE/25GbE homelab fabrics.
4. `comfyui-k8s-dra-partitionable-gpu-autoscaling-on-talos-2026` — Combining ComfyUI K8s deployments with DRA partitionable GPUs and scale-to-zero.
