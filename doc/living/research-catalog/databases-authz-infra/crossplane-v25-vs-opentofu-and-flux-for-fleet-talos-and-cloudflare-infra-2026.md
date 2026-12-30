# Crossplane `v2.5` vs. OpenTofu & Flux for `fleet`, Talos & Cloudflare Infra

- **Slug**: `crossplane-v25-vs-opentofu-flux-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Crossplane (`v2.0`–`v2.5`, 2025–Dec 2026) Deep Dive](./crossplane-v20-to-v25-2025-2026-namespaced-xrs-mrs-selective-crds-operations-and-rbac-hardening-2026.md)
  - [`cert-manager` (`v1.18`–`v1.22.0`) Deep Dive](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
  - [Cilium (`1.18`–`1.20`) & Tetragon (`1.8`) on Talos](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)

## 1. Summary & Control-Plane Architecture Split

With **Crossplane `v2.5`** (Dec 2026; `v1.20` EOL in Nov 2026, `v2.6` in development) introducing **namespaced Composite Resources (`scope: Namespaced` default)**, **namespaced Managed Resources**, **selective Managed Resource Definitions (MRDs)**, **native composition of any Kubernetes resource**, and alpha **Operations** ([Crossplane What's New in v2](https://docs.crossplane.io/latest/whats-new/)), Crossplane is dramatically cleaner than `v1.x`—yet it still does **not** replace **OpenTofu** or **Flux** across every layer of `developing-today/code`'s infrastructure. The cleanest, lowest-overhead architecture splits ownership strictly by blast radius and lifecycle:

1. **Bootstrap & External Edge/Cloud (`OpenTofu` in CI)**: Talos machine configs/cluster bootstrap, Cloudflare DNS/R2/Workers/Nix binary cache buckets, and GCP IAM/projects—explicit `plan`/`apply` with zero in-cluster controller overhead and no chicken-and-egg cluster dependency.
2. **In-Cluster Platform & Workload GitOps (`Flux`)**: Reconciles Kubernetes manifests, Helm releases (`Cilium`, `cert-manager`, `CloudNativePG`, `LINSTOR`), and `fleet` workloads continuously from Git with minimal RAM footprint.
3. **Self-Service Multi-Tenant Application APIs (`Crossplane v2.5`, Deferred Until Needed)**: Only introduce Crossplane `v2.5` once `fleet` or `Super` needs tenant-facing, RBAC-scoped namespaced XRs (`spec.crossplane`, `defaultCompositionUpdatePolicy: Manual`, scale subresource for HPA/KEDA) that atomically compose both Kubernetes workloads and external cloud resources.

## 2. Control-Plane Comparison Matrix

| Dimension                                 | Crossplane `v2.5`                                                                                     | OpenTofu (CI / CLI)                                                    | Flux / ArgoCD (GitOps)                                     |
| ----------------------------------------- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ---------------------------------------------------------- |
| **Reconciliation Model**                  | Continuous Kubernetes controller loop (+ alpha one-shot `Operation`/`CronOperation`/`WatchOperation`) | Explicit human/CI `plan` → `apply`                                     | Continuous Git → Kubernetes API sync                       |
| **Bootstrap Dependency**                  | Requires a running Kubernetes cluster + API server                                                    | Zero cluster dependency (bootstraps Talos/Cloudflare/GCP from scratch) | Runs inside cluster; manages post-bootstrap K8s state      |
| **Multi-Tenant Self-Service**             | Native (`scope: Namespaced` XRs + MRs + K8s RBAC; no v1 Claims)                                       | Requires external wrapper (Atlantis, Terragrunt, custom CI)            | Namespace-scoped K8s manifests + `Kustomization` RBAC      |
| **API Server & RAM Overhead**             | Medium–high (provider pods + composition functions; mitigated by selective MRDs)                      | Zero in-cluster RAM/CPU; zero CRDs                                     | Low (small Go controllers; handful of CRDs)                |
| **Drift Handling & Ownership**            | Continuous self-healing; alpha `Operations` use SSA force ownership                                   | Drift detected on scheduled `plan`; explicit state file                | Continuous Git-to-cluster reconciliation via SSA           |
| **Best Role for `developing-today/code`** | Future `fleet` / `Super` self-service tenant XR APIs                                                  | Cloudflare DNS/R2, GCP IAM/Ultra credits, Talos bootstrap              | In-cluster Talos addons & `fleet`/`id`/`Super` deployments |

## 3. Mechanics & Key `v2.5` Trade-Offs

### Where Crossplane `v2.5` Genuinely Improved Over `v1.x`

- **Eliminated `Claim` Indirection**: V2 XRDs default to `scope: Namespaced` (placing Crossplane metadata under reserved `spec.crossplane` and `status.crossplane` paths) and can only compose resources in the same namespace, aligning directly with Kubernetes namespace RBAC ([Crossplane v2.5 XRDs](https://docs.crossplane.io/latest/composition/composite-resource-definitions/)).
- **Selective MRD Activation**: Operators activate only the specific cloud Managed Resources they actually use instead of flooding etcd and the Kubernetes API server with hundreds of unused provider CRDs.
- **Native Composition of Any K8s Resource**: Compositions emit standard `Deployment`, `Service`, `Certificate`, or `Cluster` (CNPG) objects directly—eliminating `provider-kubernetes` `Object` wrappers.
- **Scale Subresource & Manual Revision Pinning**: XRDs can expose the Kubernetes `scale` subresource (working with `kubectl scale`, HPA, and KEDA) and set `defaultCompositionUpdatePolicy: Manual` so composition upgrades do not silently mutate production tenant XRs.

### Failure Modes & Operational Risks

1. **Controller Fighting / SSA Force-Ownership Collisions**: Running Flux alongside Crossplane `v2.5` Compositions or alpha `Operations` (which use Server-Side Apply with **force ownership** and cannot delete resources or set GC owner references) causes reconciliation thrashing if both controllers manage the same object fields. Rule: Flux owns the **XRD, Composition, and XR manifest**; Crossplane exclusively owns the **composed child resources**.
2. **Upjet Provider Memory Footprint on Homelab**: Even with selective MRDs, Upjet (Terraform-bridged) providers spawn long-lived Go/provider binaries inside the cluster—unnecessary overhead on a compact Threadripper Talos cluster when Cloudflare R2/DNS and GCP IAM change infrequently via OpenTofu CI.
3. **Reserved Schema Collision (`status.crossplane`) & Alpha `Operations` Retry Loops**: Upgrading custom v2 XRDs to `v2.5` reserves `status.crossplane` (overwriting custom fields there), and invalid OCI function references in `Operations` retry indefinitely without incrementing failure limits ([Crossplane v2.5 Deep Dive](./crossplane-v20-to-v25-2025-2026-namespaced-xrs-mrs-selective-crds-operations-and-rbac-hardening-2026.md)).
4. **RBAC Blast Radius**: Always run `v2.5+` (which enforces Nov 2026 RBAC hardening: namespaced XRs cannot hijack cluster-scoped objects, and generated `ClusterRole`s recompute strictly from owned CRDs).

## 4. Cross-Platform, Wasm & Android Implications

- Control-plane tooling (`OpenTofu`, `Flux`, `Crossplane`) runs strictly server-side (Linux x86_64/arm64 on Talos/CI), while Composition Functions can be authored in Rust or Go and shipped as OCI images.
- Client surfaces (`id`, `Launchpad`, `Super` web/Wasm/Android) never talk to Crossplane or OpenTofu directly; they submit declarative intent to `fleet`'s API, which translates approved tenant actions into Git commits (Flux/OpenTofu) or namespaced XRs (if Crossplane is enabled).

## 5. Concrete Relevance to `developing-today/code`

- **`Fleet`**: Keep `fleet`'s Cloudflare R2 Nix binary cache, DNS records, and Talos cluster bootstrap in **OpenTofu**, and keep in-cluster `fleet` services in **Flux**. Evaluate Crossplane `v2.5` only when `fleet` offers self-service multi-tenant sandboxes requiring atomic K8s + external cloud resource provisioning per namespace.
- **`Super` & `Launchpad`**: If `Super`/`Launchpad` expose one-click tenant workspaces (each needing a CNPG `Database`/`DatabaseRole`, `cert-manager` cert, and an R2 prefix), a single namespaced Crossplane `v2.5` XRD (`XWorkspace`) with `defaultCompositionUpdatePolicy: Manual` provides a clean Kubernetes-native abstraction—strictly gated behind `SpiceDB`/`id-grants` authorization.
- **`id` & `Roc`**: `id` sync nodes and `ROC Arcade` static/Wasm deployments need zero Crossplane involvement; Flux + OpenTofu + Cloudflare Pages/R2 remain simpler, faster, and cheaper.

## 6. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Crossplane `v2.0`–`v2.5` makes `scope: Namespaced` the XRD default, reserves `spec.crossplane`/`status.crossplane`/`status.conditions`, drops Claims on v2 XRs (`LegacyCluster` for v1), adds selective MRDs, allows composing any K8s resource natively, supports `scale` subresource and `defaultCompositionUpdatePolicy: Manual`, and introduces alpha `Operations` (`docs.crossplane.io/latest/whats-new/`, `docs.crossplane.io/latest/composition/composite-resource-definitions/`); `v1.20` reached EOL in Nov 2026 with Nov 2026 RBAC hardening (`docs.upbound.io/reference/release-notes/uxp/`).
- **Vendor Claims**: Crossplane documentation positions `v2` as "better suited to building control planes for applications, not just infrastructure" and highlights selective MRDs as reducing cluster overhead (`docs.crossplane.io/latest/whats-new/`).
- **Speculation / Engineering Judgement**: Deferring Crossplane `v2.5` on our Threadripper Talos homelab until multi-tenant `fleet`/`Super` self-service XRs are actively required avoids unnecessary Upjet RAM overhead and Flux/Crossplane SSA ownership complexity while keeping the door cleanly open for `v2.5+` adoption later.

## 7. Primary Citations

- [Crossplane Docs — What's New in v2 (`Namespaced` XRs/MRs, Selective MRDs, `Operations`)](https://docs.crossplane.io/latest/whats-new/)
- [Crossplane `v2.5` Docs — Composite Resource Definitions (`scope`, `scale`, `defaultCompositionUpdatePolicy`)](https://docs.crossplane.io/latest/composition/composite-resource-definitions/)
- [Crossplane `v2.5` Docs — Operations (`Operation`, `CronOperation`, `WatchOperation`)](https://docs.crossplane.io/latest/operations/operation/)
- [Upbound Crossplane Release Notes (`v1.20.15` EOL, `v2.2`–`v2.5` RBAC Hardening, Nov 2026)](https://docs.upbound.io/reference/release-notes/uxp/)
