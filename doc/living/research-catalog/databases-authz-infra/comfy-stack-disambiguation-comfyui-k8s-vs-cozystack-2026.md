# "Comfy Stack" Naming Disambiguation: Cozystack (`v1.6`–`v1.8`) vs. ComfyUI Kubernetes Deployment Stack (2026)

- **Slug**: `comfy-stack-disambiguation-comfyui-k8s-vs-cozystack-2026`
- **Category**: Kubernetes Platforms, Bare-Metal Private Cloud & GPU Workloads
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Cozystack `v1.8` Keycloak CVE-2026-127227 & ComfyUI K8s Audit Starter](./cozystack-v18-cve-audit-and-comfyui-k8s-helm-starter.md)
  - [Starter: Cozystack `v1.6.0` Talos + KubeVirt + LINSTOR Evaluation](./starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026.md)
  - [Talos Linux 1.15 Hypervisor & Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Naming Verification

No upstream infrastructure project is officially named **"Comfy stack"**; in practice, the phrase conflates **two distinct 2026 ecosystems** that both intersect Kubernetes and homelab/bare-metal operations:

1. **Cozystack (`cozystack/cozystack`)** — an open-source bare-metal private-cloud platform built directly on **Talos Linux + KubeVirt + LINSTOR/DRBD + Cilium + Kamaji** (almost certainly the intended match alongside Talos/DRBD/LINSTOR/Kubernetes in Lane 4's scope). In late 2026, Cozystack shipped **`v1.6.0`** (Talos tenant workers, Keycloak SSO, `SecurityGroup` CRD) through **`v1.8.0`** and a critical **December 22, 2026** security patch fixing **Keycloak `CVE-2026-127227` (CVSS 9.6)** ([cozystack/cozystack Releases](https://github.com/cozystack/cozystack/releases), [Cozystack 1.6 Blog](https://cozystack.io/blog/2026/08/cozystack-1-6-talos-workers-tenant-sso-security-groups-hierarchical-quotas/)).
2. **ComfyUI Deployment Stack (`Comfy-Org/ComfyUI`)** — the modular Python diffusion/generative-media workflow engine (`github.com/Comfy-Org/ComfyUI`), deployed on Kubernetes via Helm charts (`yanwk/comfyui-boot` StatefulSet, Gateway API `HTTPRoute`, NVIDIA GPU runtime) or serverless GPU workers (`runpod/worker-comfyui`, dynamic per-workflow containers) ([OpenTenant ComfyUI Helm](https://opentenant.org/helm/comfyui/comfyui), [Runflow 2026 ComfyUI Deploy Guide](https://www.runflow.io/blog/comfyui-deploy-self-host-serverless-managed)).

## 2. Cozystack (`v1.6` → `v1.8` + Dec 22, 2026 Patch) Deep-Dive

- **Talos Linux Tenant Workers (`v1.6.0`, Jul/Aug 2026)**: Replaced Ubuntu + `kubeadm` tenant workers with **Talos Linux** via Cluster API Bootstrap Provider Talos (single system disk, CDI image delivery, `MachineHealthCheck` auto-remediation with `maxUnhealthy: 50%`) ([Cozystack 1.6](https://cozystack.io/blog/2026/08/cozystack-1-6-talos-workers-tenant-sso-security-groups-hierarchical-quotas/)).
- **Tenant OIDC SSO & `SecurityGroup` CRD (`v1.6.0`)**: Tenant-controlled OIDC (`System` Keycloak, `CustomConfig`, or `None`) for Kubernetes + Grafana, plus namespace-scoped `SecurityGroup` (`sdn.cozystack.io/v1alpha1`) generating `CiliumNetworkPolicy` (note: in `v1.6`, rules are additive allow-only—an empty rule list is **not** default-deny).
- **`v1.8.0` & Dec 22, 2026 Security Release** ([Releases](https://github.com/cozystack/cozystack/releases)):
  - **Critical Security Fix (`CVE-2026-127227`, CVSS 9.6)**: Upgraded Keycloak `26.8.2-3` -> `26.8.4-0` (`#5815`/`#5796`). Without this patch, in any realm with an external IdP, a user holding _any_ brokered account could log in as another local user in that realm—**including administrators**.
  - **Infra Hardening**: Private-CA S3 backup trust, Gateway API `TLSRoute v1`, single-replica NATS fixes, `linstor-controller` liveness timeout raised from `5s` to `15s`, Velero AWS plugin `v1.14.5`, logs-store disk alerts, and sub-tenant quota containment (`v1.6.9` / `v1.7` backports).

## 3. ComfyUI Kubernetes & Serverless Stack (2026)

- **Kubernetes Helm Pattern (`comfyui/comfyui`)**: Defaults to a `StatefulSet` (`yanwk/comfyui-boot`, 50 GiB PVC with per-subdirectory `subPath` mounts preserving the ComfyUI binary layer), exposing ports `8188` (ComfyUI) and `8080` (code-server), Gateway API `HTTPRoute` (`gateway.networking.k8s.io/v1`), NVIDIA device plugin (`nvidia.com/gpu` taint tolerations) or `runtimeClassName: nvidia`, built-in `customNode405Fix`, and optional read-only `managerConfig` ConfigMap ([OpenTenant Helm](https://opentenant.org/helm/comfyui/comfyui)).
- **Serverless vs. Self-Host Trade-Offs**: Serverless (`runpod/worker-comfyui`, dynamic per-workflow containers) scales to zero and avoids idle GPU burn, while self-hosted Kubernetes/air-gapped deployments avoid vendor API lock-in and keep sensitive assets on-prem. Exposed public ComfyUI ports remain the #1 self-hosting security footgun ([Runflow 2026](https://www.runflow.io/blog/comfyui-deploy-self-host-serverless-managed)).

## 4. Concrete Relevance to `developing-today/code`

- **Homelab Bare-Metal Private Cloud**: Track **Cozystack `v1.8+`** (strictly with the Dec 22, 2026 Keycloak `26.8.4-0` `CVE-2026-127227` patch) as the integrated Talos + KubeVirt + LINSTOR/DRBD + Cilium reference stack, and verify `SecurityGroup` default-deny assumptions before exposing multi-tenant workloads.
- **GPU Media Pipelines**: If running **ComfyUI** on homelab Kubernetes, deploy behind Gateway API `HTTPRoute` + auth proxy (never expose port `8188` publicly) with pinned custom-node versions and PVC `subPath` separation.

## 5. Verification & Epistemic Notes

- **Verified Facts**: Cozystack `v1.6.0` (Jul/Aug 2026), `v1.8.0` (Dec 9, 2026), Dec 22, 2026 Keycloak `26.8.4-0` (`CVE-2026-127227`, CVSS 9.6), LINSTOR probe `5s -> 15s`, ComfyUI Helm `StatefulSet`/`HTTPRoute`/`yanwk/comfyui-boot`, and Runflow's 2026 serverless/self-host guide are verified from GitHub Releases and primary docs.
