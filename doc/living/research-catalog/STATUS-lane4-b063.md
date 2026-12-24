# Research Library Status — Lane 4 Batch `lane4-b063`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b063` (`research-library-lane4-b063-v1`)
- **Timestamp**: `2026-12-24T15:56:00Z`
- **Base Commit**: `50a612e21b4f2235e3c175ffbd4e611eb13a9c5b`
- **Tracking**: `Refs #20785`

## Completed This Batch

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `kubernetes-kep-5732-topology-aware-workload-scheduling-and-compositepodgroup-2026` | Kubernetes Scheduling & Topology | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `k8s-138-compositepodgroup-topology-constraints-for-fleet-starter`, `kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026` | `Refs #20785` | K8s `v1.38` (Dec 17, 2026) promotes KEP-5732 (`TopologyAwareWorkloadScheduling`) and `CompositePodGroup` (`scheduling.k8s.io/v1beta1`) to Beta (disabled by default): multi-level zone→rack placement in `O(#pods * #nodes)`, `compositepodgroup-protection` finalizer, and `workloadbuilder` library | Test `CompositePodGroup` + Kueue + DRA on `v1.38` Talos cluster |
| `openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026` | AuthZ / Zanzibar / ReBAC | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `openfga-weighted-graph-cve-2026-55689-and-spicedb-eval-for-id-starter`, `openfga-115-to-late-2026-querier-ast-cves-modular-models-and-authzen-2026`, `spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026` | `Refs #20785` | OpenFGA `v1.21+` adds `weighted_graph_check` v2 parity logging (`#3149`, `#3182`), cache fix (`#3086`), `CVE-2026-55689` OIDC issuer+audience startup gate, and `CVE-2026-55170` MySQL migration 008; SpiceDB `v1.56.2` still leads on `ZedToken` causal consistency & CRDB/Spanner backing | Track OpenFGA v2 `Expand`/`ListUsers` rollout & benchmark `weighted_graph_check` p99 |
| `xcp-ng-83-lts-live-leaf-coalesce-qcow2-linstor-and-xapi-2026-refresh` | Hypervisor & LINSTOR Infra | `databases-authz-infra` | `r2` (refresh) | `2026-12-24` | `2027-06-24` | `xcp-ng-83-live-leaf-coalesce-and-linstor-rpu-runbook-for-homelab-starter`, `xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026` | `Refs #20785` | XCP-ng `8.3 LTS` Aug–Dec 2026 updates deliver QCOW2 live leaf coalesce, 10x faster QCOW2 SR scans (`3m20s`→`20s`), 2–2.5x migration speedup, automatic LINSTOR DB backups, 35% faster XOSTOR scans, XO Lite `0.27.0`, Guest Tools `9.2.445`, and critical patches (`XSA-513`, `XSA-515`, `XSA-521`, `VSA-2026-062`) | Evaluate `XCP-ng 9.0 Alpha` (Dec 2026) kernel/Xen upgrade path |
| `k8s-138-compositepodgroup-topology-constraints-for-fleet-starter` | K8s Topology Scheduling | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `kubernetes-kep-5732-topology-aware-workload-scheduling-and-compositepodgroup-2026`, `kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026` | `Refs #20785` | Starter spec for `v1.38` feature gates, non-empty Talos topology labels, and `workloadbuilder` | Pending `v1.38` Talos staging cluster |
| `openfga-weighted-graph-cve-2026-55689-and-spicedb-eval-for-id-starter` | AuthZ Hardening | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026`, `spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026` | `Refs #20785` | Starter spec for SpiceDB vs. OpenFGA selection, `CVE-2026-55689` OIDC gate, and v2 parity logs | Pending AuthZ deployment audit |
| `xcp-ng-83-live-leaf-coalesce-and-linstor-rpu-runbook-for-homelab-starter` | Homelab Hypervisor Ops | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `xcp-ng-83-lts-live-leaf-coalesce-qcow2-linstor-and-xapi-2026-refresh`, `incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026` | `Refs #20785` | Starter spec for master-first RPU, LINSTOR DB backup verification, and Guest Tools `9.2.445` | Pending homelab XCP-ng test pool |

## Newly Queued for Lane 4 (`lane4-b064+`)

- `xcp-ng-90-alpha-dec-2026-xen-420-kernel-and-xostor-roadmap-2026`
- `comfyui-k8s-dra-partitionable-gpu-autoscaling-on-talos-2026`
- `drbd-mainline-linux-72-in-tree-vs-dkms-packaging-on-talos-and-xcp-ng-2026`
- `cockroachdb-v262-15-lts-dec-2026-multi-region-and-spanner-graph-comparison-2026`
