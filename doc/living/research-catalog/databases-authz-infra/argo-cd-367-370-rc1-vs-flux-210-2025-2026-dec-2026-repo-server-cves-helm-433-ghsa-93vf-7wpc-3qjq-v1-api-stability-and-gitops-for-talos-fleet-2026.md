# Argo CD (`v3.5.13` / `v3.6.7` / `v3.7.0-rc1`) vs. Flux (`v2.8`–`v2.10`, 2025–2026): December 2026 Repo-Server Security Wave, Helm `4.3.3` (`GHSA-93vf-7wpc-3qjq`), Stable `v1`/`v2` APIs, and GitOps for Talos Linux and `Fleet`

- **Catalog Lane**: Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status**: Active Reference Deep-Dive (Verified December 26, 2026)
- **Tracking**: `Refs #20785`
- **Minimum Safe Security Floor**: **Argo CD `>= v3.6.7`** (or **`>= v3.5.13`** on the `3.5` line; remediates the Dec 15, 2026 repo-server RCE wave and bundles Helm `4.3.3` for `GHSA-93vf-7wpc-3qjq`); **Flux `>= v2.10`** (all default-install APIs promoted to stable `v1`/`v2`).

## Executive Summary

Both **Argo CD** and **Flux** are CNCF Graduated, Apache-2.0 GitOps engines, yet by December 2026 they have crystallized around sharply opposite operational philosophies that directly govern how `Fleet` and Talos Linux homelab clusters reconcile Kubernetes manifests, Helm charts, and multi-tenant workloads ([Argo CD vs Flux — MeteorOps, Dec 18, 2026](https://meteorops.com/blog/argocd-vs-flux)):

1. **Argo CD (`v3.0` May 2025 -> `v3.6.7` / `v3.7.0-rc1` Dec 15, 2026)** is a full **GitOps platform** with a built-in Web UI, SSO, AppProjects, and its own RBAC layer, shipping **SLSA Level 3 provenance** and **cosign** signatures for container images and CLI binaries ([Argo CD GitHub Releases](https://github.com/argoproj/argo-cd/releases); [Argo CD Release Cadence](https://argo-cd.readthedocs.io/en/latest/developer-guide/release-process-and-cadence/)). Its **December 15, 2026 security wave (`v3.6.7` / `v3.5.13`)** closed two critical repo-server command execution advisories alongside Helm `4.3.3` (`GHSA-93vf-7wpc-3qjq`), making older `3.x` installs an immediate upgrade priority.
2. **Flux (`v2.8`–`v2.10`, 19 releases in 2026)** survived the February 2024 Weaveworks shutdown cleanly under CNCF governance (9 core maintainers across ControlPlane, three other companies, and three independents; shipped by Microsoft in AKS/Azure Arc and documented by GitLab). With **Flux `v2.10` (October 2026)** promoting `Alert` and `Provider` to `v1`, **every API in a default Flux install is now stable (`v1`/`v2`)**, while running just **4 lightweight controllers** with no UI, no extra API server, and pure Kubernetes RBAC ([Argo CD vs Flux — MeteorOps](https://meteorops.com/blog/argocd-vs-flux)).

## 1. Release Cadence & Late-2026 Security Floor

### Argo CD (`v3.0`–`v3.7.0-rc1`, Dec 2026)

- **Quarterly lifecycle**: Argo CD cuts a minor release every three months (first Tuesday of Feb, May, Aug, Nov) with a 7-week RC feature freeze; only the **three most recent minor lines** receive security patches (`v3.7.0-rc1` cut Dec 15, 2026 for Feb 2, 2027 GA; `v4.0` targeted for Nov 2, 2027 GA) ([Argo CD Release Process and Cadence](https://argo-cd.readthedocs.io/en/latest/developer-guide/release-process-and-cadence/)).
- **October–December 2026 security wave**: 28 of Argo CD's 38 published advisories landed in four batches between October 7 and December 15, 2026, culminating in **`v3.6.7`** and **`v3.5.13`** ([MeteorOps](https://meteorops.com/blog/argocd-vs-flux); [Argo CD Releases](https://github.com/argoproj/argo-cd/releases)). Key Dec 15, 2026 remediations include:
  - **Two critical repo-server command execution advisories** (`ghsa-patches-dec-15-2026-release-3.6`).
  - **Bundled Helm `4.3.2 -> 4.3.3` (`GHSA-93vf-7wpc-3qjq`)**: Breaking security change—Helm now **refuses every `http://`, `https://`, and `file://` `$ref`** inside a chart's `values.schema.json` / values ([Argo CD Releases](https://github.com/argoproj/argo-cd/releases)).
  - **Hardening fixes**: Refuses Helm `--post-renderer` inside the Kustomize Helm wrapper; refuses implicit bare Git repositories; stops forwarding client-supplied Argo CD headers to extension backends; escapes SVG status badge text; fixes `ARGOCD_GPG_ENABLED=false` skipping only the first source integrity check; prevents `PodLogs` stack overflow on cyclic `parentRefs`.

### Flux (`v2.8`–`v2.10`, 2026)

- **Active CNCF cadence**: Shipped **19 releases in 2026** across minor versions **`2.8`, `2.9`, and `2.10`** (`v2.11` planned Q1 2027) ([MeteorOps](https://meteorops.com/blog/argocd-vs-flux)).
- **API maturity**: `v2.10` (October 2026) promoted alerting APIs (`Alert`, `Provider`) to `v1`, making **100% of default-install Flux CRDs stable (`v1`/`v2`)**. By contrast, Argo CD's core `Application`, `AppProject`, and `ApplicationSet` CRDs remain `argoproj.io/v1alpha1` (stable in practice for ~8 years, though flagged by strict CRD-maturity audits).

## 2. Architecture, Defaults & Trade-Off Comparison

| Dimension                    | Argo CD (`v3.6.7` / `v3.7.0-rc1`)                                                                              | Flux (`v2.10`)                                                                                                          |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| **Operational Footprint**    | Multi-component platform: API server, repo-server, application controller, Redis, Dex/SSO, Web UI              | **4 small controllers** (`source`, `kustomize`, `helm`, `notification`); no built-in UI or API server                   |
| **AuthZ & Tenancy**          | Own RBAC model + `AppProject` boundaries + SSO UI                                                              | Pure **Kubernetes RBAC** + Git repository permissions                                                                   |
| **Default Reconciliation**   | Manual sync; `automated`, `prune`, and `selfHeal` are **all opt-in**                                           | Continuous drift correction **on by default** for `Kustomization`; `prune` is a required explicit field                 |
| **Helm Execution Model**     | Runs **`helm template`** and applies rendered YAML (no Helm release objects or Helm lifecycle hooks/rollbacks) | Executes **real Helm installs, upgrades, and rollbacks** via `helm-controller`                                          |
| **API Stability (Dec 2026)** | `argoproj.io/v1alpha1` (`Application`, `AppProject`, `ApplicationSet`)                                         | **All default APIs at `v1` or `v2`** (since `v2.10`, Oct 2026)                                                          |
| **Supply-Chain Provenance**  | **SLSA Level 3** provenance + `cosign` signatures for images and CLI binaries                                  | CNCF signed container releases; smaller attack surface without repo-server UI/extension surface                         |
| **Primary Failure Modes**    | Repo-server command-injection / chart-rendering blast radius; Helm `4.3.3` `$ref` schema breakages on upgrade  | No built-in visual diff/rollback UI; community support is best-effort unless paired with vendor SLA (e.g. ControlPlane) |

Sources: [Argo CD GitHub Releases](https://github.com/argoproj/argo-cd/releases), [Argo CD Release Cadence](https://argo-cd.readthedocs.io/en/latest/developer-guide/release-process-and-cadence/), [Argo CD vs Flux — MeteorOps (Dec 18, 2026)](https://meteorops.com/blog/argocd-vs-flux).

## 3. Concrete Relevance & Recommendations for Talos Linux, `Fleet` & Homelab

1. **Default to Flux `v2.10+` for lean Talos Linux homelab & `Fleet` clusters**: On resource-bounded Threadripper/Talos clusters managed declaratively via Git and Omni, Flux's 4-controller footprint, native Kubernetes RBAC, real Helm release lifecycle (critical for LINSTOR/Piraeus, Cilium, and CloudNativePG charts that rely on Helm hooks/upgrades), and 100% stable `v1`/`v2` CRDs avoid maintaining Argo CD's Redis + API server + repo-server attack surface.
2. **Choose Argo CD `>= v3.6.7` when multi-user visibility and SSO approvals matter**: For `Launchpad` or multi-operator `Fleet` environments where humans need a Web UI, SSO login, visual resource trees, and manual-sync promotion gates, deploy Argo CD **`>= v3.6.7`** (or `v3.7.0` after Feb 2, 2027 GA) and verify `cosign` / SLSA L3 signatures in CI.
3. **Audit Helm charts before upgrading past Helm `4.3.3` (`GHSA-93vf-7wpc-3qjq`)**: Scan any internal or third-party Helm charts in `developing-today/code` for external `http://`, `https://`, or `file://` `$ref` entries in `values.schema.json`, as Helm `4.3.3` now hard-rejects them.
4. **Never combine unpinned `v1alpha1`/repo-server extensions with untrusted PR previews**: If running Argo CD ApplicationSets on PRs, enforce `>= v3.6.7`, disable untrusted Kustomize Helm post-renderers, and isolate repo-server pods with Cilium/Tetragon policies.

## Related Catalog Entries

- [Crossplane `v2.5` vs. OpenTofu and Flux for `Fleet`, Talos, and Cloudflare Infrastructure (2026)](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)
- [Talos Linux `1.15`: Post-Quantum CA (`P-384` / `ML-DSA`) and CIS v2 Refresh (2026)](./talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh.md)
- [Sidero Omni (`1.14`–`1.15.1`): FIPS, etcd CA Rotation, Host Pools, and SideroLink PSK (2026)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
- [Cilium (`1.18`–`1.20`) and Tetragon (`1.8`, 2025–2026): eBPF Gateway API, ExternalAuth, TCPRoute, Multi-Pool IPAM, and Stateful Runtime Policies](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [Kubernetes (`1.36`–`1.38`): DRA, CGO-Free Kubelet, and Gateway API (2026)](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- [Cozystack (`1.7`–`1.8`): `blockstor`, Go LINSTOR, `talm`, Talos `1.14`, DRBD/ZFS Gotchas, and CNCF Incubation (2026)](./cozystack-17-to-18-blockstor-go-linstor-talm-talos-114-drbd-zfs-gotchas-and-cncf-incubation-2026.md)
