# `cert-manager` v1.22 & `csi-driver-spiffe` vs. SPIRE on Talos Kubernetes for `fleet` & `launchpad`

- **Slug**: `cert-manager-v122-csi-driver-spiffe-vs-spire-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b048` (`research-library-lane4-b048-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [`cert-manager` (`v1.18`–`v1.22.0`, 2025–Dec 2026) Deep Dive](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
  - [SPIFFE / SPIRE Workload Identity on Kubernetes & Talos](./spiffe-spire-workload-identity-k8s-talos-2026.md)
  - [SPIFFE Federation & Nested SPIRE Homelab Starter](./spiffe-federation-and-nested-spire-homelab-starter.md)

## Decision Framing

Both `cert-manager` + `csi-driver-spiffe` and full SPIRE issue short-lived SPIFFE X.509 SVIDs to Kubernetes pods without storing private keys in etcd `Secret`s, but they optimize for different operational boundaries on Talos Linux.

| Dimension                                 | `cert-manager v1.22` + `csi-driver-spiffe v0.15.1`                                                            | SPIRE Server + Agent                                                          |
| :---------------------------------------- | :------------------------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------- |
| **Operational Footprint**                 | Reuses existing `cert-manager` control plane + one CSI DaemonSet                                              | Separate SPIRE Server, DB, Agent DaemonSet, Workload Registrar/Controller     |
| **Public Ingress / ACME TLS**             | Native (Cloudflare DNS-01, Gateway API, ARI)                                                                  | Not a public ACME issuer (still need `cert-manager` at edge)                  |
| **Multi-Cluster / Bare-Metal Federation** | Limited to Kubernetes pods backed by `cert-manager` issuers                                                   | Native SPIFFE bundle federation + nested SPIRE across bare-metal/VMs/clusters |
| **Talos Linux Caveat**                    | Requires `rshared` mount propagation for `Bidirectional` CSI mount; avoid co-installing `csi-driver` (`#668`) | Requires Workload API Unix socket hostPath / CSI driver configuration         |

## Recommendation Sketch

- **Single Talos Cluster (`launchpad` / homelab)**: Standardize on `cert-manager v1.22` for edge Cloudflare DNS-01 + Gateway API TLS and `csi-driver-spiffe` for intra-cluster mTLS.
- **Multi-Cluster / Hybrid (`fleet` spanning Talos + XCP-ng/IncusOS bare metal)**: Use `cert-manager` at the public ingress boundary and graduate workload identity to federated SPIRE once non-Kubernetes nodes need SVIDs.
