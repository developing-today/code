# Research Library Status — Lane 4 Batch 015 (`databases-authz-infra`)

- **Series ID**: `research-library-lane4-b015-v1`
- **Date**: 2026-12-21
- **Tracking**: Refs #20785
- **Base Commit**: `8bf2e5591724f552c7b3ddc465e63689fb3d9832`

## Batch 015 Deliverables (7 Files, 100% File-Disjoint)

### Deep Research (`r2`)

1. `doc/living/research-catalog/software-tools/xcpng-xen-orchestra-xostor-linstor-drbd.md` — XCP-ng 8.3 LTS + Xen Orchestra + XOSTOR (GPLv3 `LinstorSR` on LINBIT LINSTOR/DRBD, 1/2/3 immutable replica count, dedicated >=10G DRBD NIC, 2 TiB VHD cap until SMAPIv3 vs. 16 TiB QCOW2 GA on other SRs).
2. `doc/living/research-catalog/software-tools/cockroachdb-multiregion-raft-follower-reads.md` — CockroachDB `ZONE` vs. `REGION` survival goals, `REGIONAL BY TABLE` / `REGIONAL BY ROW` (with `crdb_region`, auto-rehoming, Super Regions, per-partition failover) / `GLOBAL` trade-offs, and `AS OF SYSTEM TIME follower_read_timestamp()`.
3. `doc/living/research-catalog/software-tools/cozystack-kubernetes-paas-talos-linstor-kubeovn.md` — Canonical **Cozystack** (CNCF Apache 2.0, vs. "Comfy stack") **v1.8** (Dec 15, 2026): dedicated per-tenant `EtcdCluster` + Kamaji `DataStore`, `cozyplane` eBPF CNI/VPC replacing Kube-OVN+Cilium+kube-proxy, experimental `Blockstor` LINSTOR-compatible backend, Talos 1.14.4/1.13.12 KubeVirt escape fix, and dynamic Credentials API.

### Newly Queued Starter Drafts (`r1`)

4. `doc/living/research-catalog/software-tools/kube-ovn-cni-kubernetes-vpc-multitenancy.md` — Kube-OVN OVS/OVN VPCs and KubeVirt live-migration networking vs. eBPF `cozyplane`.
5. `doc/living/research-catalog/software-tools/kamaji-hosted-kubernetes-control-planes.md` — Clastix Kamaji pod-hosted control planes, Talos worker bootstrap, and datastore backends.
6. `doc/living/research-catalog/protocols-standards/spicedb-openfga-cedar-rebac-abac-comparison.md` — Hybrid ReBAC (SpiceDB/OpenFGA) + ABAC (Cedar) authorization and Wasm edge evaluation.

### Tracker

7. `doc/living/research-catalog/STATUS-lane4-b015.md` — This batch status tracker.

## Next Queue Candidates (Lane 4 Batch 016+)

- Promote `kube-ovn-cni-kubernetes-vpc-multitenancy.md`, `kamaji-hosted-kubernetes-control-planes.md`, and `spicedb-openfga-cedar-rebac-abac-comparison.md` from `r1` → `r2`.
- Deep-dive FoundationDB + Record Layer / distributed KV transactions and YugabyteDB / TiDB multi-shard SQL trade-offs vs. CockroachDB.
