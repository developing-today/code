# Crossplane `v2.5` vs. OpenTofu & Flux for `fleet`, Talos & Cloudflare Infra

- **Slug**: `crossplane-v25-vs-opentofu-flux-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Crossplane (`v2.0`–`v2.5`, 2025–Dec 2026) Deep Dive](./crossplane-v20-to-v25-2025-2026-namespaced-xrs-mrs-selective-crds-operations-and-rbac-hardening-2026.md)
  - [`cert-manager` (`v1.18`–`v1.22.0`) Deep Dive](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)

## Control-Plane Decision Sketch

| Dimension                     | Crossplane `v2.5`                         | OpenTofu (CI/CLI)                           | Flux / ArgoCD                  |
| :---------------------------- | :---------------------------------------- | :------------------------------------------ | :----------------------------- |
| **Reconciliation Model**      | Continuous Kubernetes controller loop     | Explicit `plan`/`apply` in CI               | Continuous Git → K8s sync      |
| **Multi-Tenant Self-Service** | Native (namespaced XRs/MRs + K8s RBAC)    | Requires wrapper (Atlantis/Terragrunt)      | Namespace-scoped K8s manifests |
| **Cluster Overhead**          | Medium–high (providers + functions)       | Zero in-cluster overhead                    | Low                            |
| **Best Role for Us**          | Future `fleet` app-level self-service XRs | Cloudflare DNS/R2, GCP IAM, Talos bootstrap | In-cluster K8s workload GitOps |
