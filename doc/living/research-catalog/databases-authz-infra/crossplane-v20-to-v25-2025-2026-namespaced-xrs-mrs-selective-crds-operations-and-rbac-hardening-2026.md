# Crossplane (`v2.0`–`v2.5`, Aug 2025–Dec 2026): Namespaced XRs & MRs, Selective CRDs, Operations & RBAC Hardening

- **Slug**: `crossplane-v20-to-v25-2025-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Crossplane `v2.5` vs. OpenTofu & Flux for `fleet`, Talos & Cloudflare Infra](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)
  - [`cert-manager` (`v1.18`–`v1.22.0`, 2025–Dec 2026)](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
  - [Cilium (`1.18`–`1.20`) & Tetragon (`1.8`) on Talos](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)

## 1. Executive Summary & `v2.0`–`v2.5` Evolution (2025–Dec 2026)

**Crossplane** (CNCF) turns Kubernetes into a continuous reconciliation control plane for cloud and application resources. Starting with **`v2.0` (August 2025)** and maturing through **`v2.2`–`v2.5` (late 2026)**, Crossplane underwent its biggest architectural simplification since launch — removing the awkward v1 `Claim` indirection, moving both Composite Resources (XRs) and Managed Resources (MRs) into standard Kubernetes namespaces, allowing compositions to compose _any_ Kubernetes resource natively, and introducing **Operations** for one-shot/scheduled/event-driven workflows ([Crossplane What's New in v2](https://docs.crossplane.io/latest/whats-new/), [Crossplane v2.2 — Medium](https://medium.com/todea-engineering/what-platform-teams-can-expect-from-crossplane-v2-2-1cc7bbec57d4), [Upbound Crossplane Release Notes](https://docs.upbound.io/reference/release-notes/uxp/)).

Meanwhile, upstream Crossplane **ended support for the `v1.20` line** (`v1.20.15`, Nov 2026), as well as `v2.0` and `v2.1` patches, making `v2.3+` / `v2.5` the active baseline ([Upbound Release Notes](https://docs.upbound.io/reference/release-notes/uxp/)).

## 2. Core `v2` Architectural Changes

### 2.1 Namespaced XRs, Namespaced MRs & Selective Activation

- **Namespaced XRs & No More Claims**: Modern v2 XRDs default to `scope: Namespaced`, moving Crossplane's internal fields under `spec.crossplane` (and reserving `status.crossplane` in `v2.5`). Because XRs are now namespaced directly, v1 `Claim`s are dropped on v2 XRs (preserved only under `LegacyCluster` mode for backward compatibility) ([Crossplane What's New in v2](https://docs.crossplane.io/latest/whats-new/)).
- **Namespaced Managed Resources (MRs)**: Enables standard Kubernetes namespace RBAC over who can provision cloud resources; cluster-scoped MRs are marked legacy for future removal.
- **Selective Managed Resource Definitions**: Addresses Crossplane's notorious Kubernetes API-server CRD bloat (where installing a single cloud provider used to register hundreds of unused CRDs) by letting operators activate only the MRs they actually use.
- **Compose Any Kubernetes Resource**: Compositions can now natively emit standard `Deployment`, `ConfigMap`, `Certificate`, or third-party CRDs without wrapping them inside `provider-kubernetes` `Object` boilerplate.

### 2.2 Operations (`Operation`, `CronOperation`, `WatchOperation` — Alpha in `v2.5`)

Unlike continuous compositions, **Operations** run a function pipeline once to completion (like a Kubernetes `Job`) for rolling upgrades, certificate checks, backups, or event-driven annotations via `--enable-operations` ([Crossplane v2.5 Operations](https://docs.crossplane.io/latest/operations/operation/)).

- Supports OCI function references (`--enable-pipeline-oci-references`) and response caching (`--enable-function-response-cache`).
- **Alpha Caveats**: Uses server-side apply with **force ownership** (can fight other controllers), **cannot delete resources**, does **not** set owner references for GC, and invalid OCI function references retry forever without incrementing the failure limit.

### 2.3 Breaking Changes & Security Hardening (`v2.0`–`v2.5`)

- **Removed in v2**: Native patch-and-transform composition (use Composition Functions), `ControllerConfig`, external secret stores, composite resource connection details, and default package registry.
- **UXP `2.5` Trimming**: Removed the local Web UI (`uxp-webui`), `uxp-apollo` + Postgres sidecar, and bundled Prometheus.
- **RBAC & Scope Hardening (Nov 2026)**: Namespaced XRs can no longer compose or hijack cluster-scoped objects; provider `ServiceAccount` bindings require the Deployment to run in the package runtime namespace owned by that `ProviderRevision`; generated `ClusterRole`s are recomputed on every reconcile from live owned CRDs only ([Upbound Release Notes](https://docs.upbound.io/reference/release-notes/uxp/)).

## 3. Failure Modes & Operational Trade-Offs

1. **Controller Memory & API Server Load**: Even with selective MR activation, running multiple Upjet (Terraform-bridged) providers consumes far more cluster RAM/CPU than CLI-driven OpenTofu in CI.
2. **Force-Ownership Collisions**: Combining Crossplane `Operations` or Compositions with Flux/ArgoCD GitOps requires strict field-ownership boundaries so controllers don't thrash.
3. **`status.crossplane` Schema Collision (`v2.5`)**: Upgrading to `v2.5` overwrites any custom XRD fields declared under `status.crossplane`.

## 4. Concrete Relevance to `developing-today/code`

- **`fleet` / Homelab / Cloudflare / GCP**: For a small Talos homelab + Cloudflare/GCP footprint, **OpenTofu + Flux/GitOps** remains dramatically lighter for static infrastructure (DNS, R2 buckets, GCP IAM). Adopt **Crossplane `v2.5`** only when `fleet` needs **self-service multi-tenant application APIs** where apps declare a namespaced XR that composes both Kubernetes workloads and external cloud resources under Kubernetes RBAC.

## 5. Primary Citations

- [Crossplane Docs — What's New in v2](https://docs.crossplane.io/latest/whats-new/)
- [Crossplane `v2.5` Docs — Operations](https://docs.crossplane.io/latest/operations/operation/)
- [Upbound Crossplane Release Notes (`v1.20.15` EOL, `v2.2`–`v2.5`, Nov 2026)](https://docs.upbound.io/reference/release-notes/uxp/)
- [What Platform Teams Can Expect From Crossplane v2.2 (Sep 13, 2026)](https://medium.com/todea-engineering/what-platform-teams-can-expect-from-crossplane-v2-2-1cc7bbec57d4)
