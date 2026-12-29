# Kubernetes v1.36 DRA Partitionable GPUs & Device Taints on Talos Homelab

- **Slug**: `kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter`
- **Category**: Kubernetes DRA & Homelab GPU Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking**: `Refs #20785`
- **Related Items**:
  - [Kubernetes v1.36 Dynamic Resource Allocation (DRA)](./kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026.md)
  - [Kubernetes 1.36–1.38 DRA, cgo-Free Kubelet & Gateway API (2026)](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
  - [Kubernetes 1.38 DRA Preemption & Scale-to-Zero GPU Workloads Starter](./kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads-starter.md)
  - [Kubernetes DRA PodGroup Workload Claims & Kueue Gang Scheduling (2026)](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)
  - [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [ComfyUI Homelab Kubernetes Talos GPU Passthrough](../software-tools/comfyui-homelab-kubernetes-talos-gpu-passthrough.md)

## 1. Executive Summary

**Kubernetes v1.36 ("Haru", April 22, 2026)** is the "defaults-flip" release for **Dynamic Resource Allocation (DRA)**: **DRA Core** is GA, **Prioritized Lists** reached **Stable**, and five operational primitives—**Extended Resource Support**, **Partitionable Devices**, **Device Taints & Tolerations (`DeviceTaintRule`, KEP-5055)**, **Device Binding Conditions**, and **Resource Health Status (KEP-4680)**—graduated to **Beta (default-on)** ([Kubernetes v1.36 Release Blog](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/), [Kubernetes v1.36 DRA Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/), [ScaleOps Kubernetes 1.36 Analysis](https://scaleops.com/blog/kubernetes-1-36/)).

Pairing Kubernetes `v1.36+` DRA with **Talos Linux `1.14`–`1.15+`** solves two longstanding pain points on multi-GPU homelab and `fleet` nodes: (1) isolating a single faulty or ComfyUI-dedicated GPU via **Device Taints** without tainting the entire Kubernetes Node and stranding healthy sibling GPUs; and (2) supporting heterogeneous GPU fallback (**Prioritized Lists**) and incremental migration of legacy `nvidia.com/gpu: 1` manifests (**Extended Resource Support**) without rewriting every Helm chart at once. However, Talos's immutable rootfs imposes strict **Image Factory extension pinning** and **CDI + NRI (`gpu-operator >= v26.3.1`)** requirements that operators must configure cleanly at boot-image generation time ([Talos v1.15 NVIDIA Proprietary Docs](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/hardware-and-drivers/nvidia-gpu-proprietary)).

## 2. Architecture, Evolution & Control-Plane Mechanics

### 2.1 From Legacy Device Plugins to DRA v1.36

Legacy Kubernetes Device Plugins (`nvidia.com/gpu`) exposed accelerators only as opaque integer counters per Node, forcing coarse workarounds (whole-Node taints, static MIG profiles baked at boot, and manual nodeSelector labels for GPU SKUs). DRA replaces opaque counters with structured `ResourceSlice` advertisements published by node drivers, matched against `ResourceClaim` / `ResourceClaimTemplate` objects by `kube-scheduler` ([Kubernetes v1.36 DRA Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)).

In **v1.36**, six DRA primitives interlock cleanly for homelab and `fleet` operations:

1. **Prioritized Lists (Stable)**: A `ResourceClaim` can express an ordered fallback list (e.g., request an RTX/Blackwell or H100 class first, falling back to an older A100/L4/RTX card if busy) evaluated natively inside `kube-scheduler`.
2. **Extended Resource Support (Beta)**: Lets legacy Pods continue specifying `resources.limits["nvidia.com/gpu"]: 1` while the cluster schedules and injects the device through a DRA driver under the hood—allowing cluster-side migration before rewriting app manifests.
3. **Partitionable Devices (Beta)**: Exposes physical accelerators as dynamically carvable logical instances (such as NVIDIA MIG slices) represented as independently allocatable `ResourceSlice` entries—distinct from **MPS**, which shares a single allocation across multiple consumer Pods ([ScaleOps Kubernetes 1.36](https://scaleops.com/blog/kubernetes-1-36/)).
4. **Device Taints & `DeviceTaintRule` (Beta, KEP-5055)**: Applies taints (`NoSchedule`, `NoExecute`) to individual DRA devices rather than the entire Node. Only Pods carrying matching tolerations can claim tainted GPUs.
5. **Resource Health Status (Beta, KEP-4680)**: Surfaces `allocatedResourcesStatus` directly in `Pod.status` with human-readable health messages (`Healthy`, `Unhealthy`, `Unknown`) visible in `kubectl describe pod` across both legacy Device Plugins and DRA drivers ([Kubernetes v1.36 Release Blog](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)).
6. **Device Binding Conditions (Beta) & Workload `PodGroup` Claims (Alpha)**: Binding conditions delay committing a Pod until attachable devices/FPGAs finish initialization, while Alpha `PodGroup` claim binding removes per-claim Pod sharing limits for gang-scheduled ML jobs.

### 2.2 Talos Linux `1.14`–`1.15` Immutable GPU & CDI Stack

Because Talos Linux ships an immutable, API-managed root filesystem with no SSH shell or runtime `apt`/`dnf` package installs, GPU kernel modules and userspace libraries must be baked into the boot image via **Talos Image Factory** or **Sidero Omni** ([Talos v1.15 NVIDIA Proprietary Docs](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/hardware-and-drivers/nvidia-gpu-proprietary), [Talos v1.14 Accelerator Extensions](https://docs.siderolabs.com/talos/v1.14/configure-your-talos-cluster/hardware-and-drivers/tenstorrent)):

- **Required System Extensions (NVIDIA Proprietary)**:
  - `nonfree-kmod-nvidia-production` (versioned `<nvidia-driver-version>-<talos-release-version>`) — loads `nvidia.ko`, `nvidia-modeset.ko`, `nvidia-uvm.ko`, `nvidia-drm.ko`, and `nvidia-peermem.ko`.
  - `nvidia-container-toolkit-production` (versioned `<nvidia-driver-version>`, must match the kmod version exactly) — ships userspace libraries and persistence daemon; on Talos v1.15+, the NVIDIA GPU Operator installs the container toolkit itself into `/var/lib/nvidia`.
- **CDI + NRI Operator Configuration**: Talos v1.15 documentation specifies **NVIDIA GPU Operator `v26.3.1+`** with `driver.enabled=false`, `toolkit.enabled=true`, `toolkit.installDir=/var/lib/nvidia`, `cdi.enabled=true`, and `cdi.nriPluginEnabled=true`, inside a `privileged` PodSecurity namespace ([Talos v1.15 NVIDIA Proprietary Docs](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/hardware-and-drivers/nvidia-gpu-proprietary)). Because DRA drivers inject devices into containers via **Container Device Interface (CDI)** specifications, enabling CDI + NRI is the prerequisite bridge for running the NVIDIA DRA driver cleanly on Talos.

## 3. Comparative Matrix: GPU Isolation & Sharing Modes on Talos + K8s `v1.36`

| Strategy                                  | Mechanism                                     | Isolation Level                         | Hardware Support                                     | Best Homelab / `fleet` Use Case                                                                                |
| :---------------------------------------- | :-------------------------------------------- | :-------------------------------------- | :--------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- |
| **DRA Partitionable Devices (MIG)**       | Dynamic logical `ResourceSlice` carving       | Hardware memory & SM fault isolation    | Datacenter MIG-capable GPUs (A100/H100/B200/RTX Pro) | Multi-tenant inference + CI sharing on MIG-capable cards                                                       |
| **DRA + MPS (`GpuConfig`)**               | Shared single allocation across consumer Pods | Shared GPU context / soft compute quota | Consumer & workstation GPUs (RTX 30/40/50, L4)       | Co-locating light ComfyUI / LLM workers on consumer homelab GPUs                                               |
| **DRA Device Taints (`DeviceTaintRule`)** | Per-GPU taint + Pod toleration                | Exclusive per-card scheduling gate      | Any DRA-managed NVIDIA/AMD/Tenstorrent device        | Isolating ComfyUI/interactive inference from batch CI jobs on one multi-GPU node, or quarantining a faulty GPU |
| **Legacy Device Plugin + Node Taints**    | Opaque integer count + whole-Node taint       | Coarse node-wide lockout                | All GPUs                                             | Legacy fallback only; strands healthy sibling GPUs when one card fails                                         |

## 4. Operational Gotchas & Failure Modes

Real-world Kubernetes `v1.36` DRA bring-up testing highlighted concrete traps that directly affect Talos homelab rollouts ([ScaleOps Kubernetes 1.36](https://scaleops.com/blog/kubernetes-1-36/)):

1. **Tolerations Live on the `ResourceClaim` / Allocation Path vs. Pod Spec Confusion**: Operators migrating from Node taints frequently misplace device tolerations or confuse `DeviceTaintRule` selectors; always verify toleration placement against the `v1.36` `resource.k8s.io` schema (`DeviceTaintRule` KEP-5055) and validate with `kubectl describe resourceclaim`.
2. **Talos Extension Version Skew During Upgrades**: On Talos, `nonfree-kmod-nvidia-production` is strictly bound to `<nvidia-driver-version>-<talos-release-version>`. Upgrading Talos without regenerating the Image Factory schematic breaks GPU module loading on reboot; verify post-upgrade via `talosctl read /proc/modules` and `talosctl read /proc/driver/nvidia/version` ([Talos v1.15 NVIDIA Proprietary Docs](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/hardware-and-drivers/nvidia-gpu-proprietary)).
3. **Consumer GPU Non-MIG Reality**: Partitionable Devices (MIG) require hardware MIG support. On consumer GeForce cards in a Threadripper homelab, dynamic MIG slicing is unavailable—operators should combine **DRA Device Taints** (to dedicate specific cards to ComfyUI vs. CI) with **DRA MPS (`GpuConfig`)** or time-slicing when sharing a single consumer GPU.
4. **Ghost Feature Gates & `runtime-config` Mismatches**: While DRA Core and Beta primitives flip default-on in `v1.36`, Alpha features (`PodGroup` Workload Claims, `KEP-5304` DRA Device Attributes Downward API) still require explicit API server `--runtime-config` and `--feature-gates` patches in the Talos MachineConfig (`cluster.apiServer.extraArgs`).
5. **Observability Without Automated Remediation**: `ResourceHealthStatus` (`allocatedResourcesStatus`) surfaces unhealthy GPUs in `Pod.status`, but Kubernetes itself does not auto-taint or auto-evict unless paired with a health controller or `DeviceTaintRule` automation loop ([ScaleOps Kubernetes 1.36](https://scaleops.com/blog/kubernetes-1-36/)).

## 5. Cross-Platform, Wasm & Android Implications

- **Server / Bare-Metal Linux Only**: DRA and Talos GPU extensions are strictly Linux `x86_64` / `arm64` cluster-control-plane concerns; neither runs in Wasm or Android.
- **Downstream Impact on Mobile & Web Clients (`id`, `Launchpad`, `Super`)**: Isolating interactive inference/media GPUs from batch CI jobs via `DeviceTaintRule` and automatic SKU fallback via Prioritized Lists directly protects P99 inference latency for Android and Wasm web clients hitting `fleet`-hosted ComfyUI, speech, or LLM endpoints.

## 6. Concrete Relevance to `developing-today/code`

- **`Fleet` & Threadripper Homelab (Talos `1.14`–`1.15` + K8s `1.36+`)**:
  - Pin Talos Image Factory schematics with matching `nonfree-kmod-nvidia-production` + `nvidia-container-toolkit-production` (or OSS kernel modules where supported) and deploy `gpu-operator >= v26.3.1` with `cdi.enabled=true` and `cdi.nriPluginEnabled=true`.
  - Apply `DeviceTaintRule` to reserve primary VRAM cards for interactive **ComfyUI** / LLM serving (`workload=interactive-gpu:NoSchedule`) while routing headless CI GPU tests and `Roc` shader/renderer checks onto untainted or fallback cards via **Prioritized Lists**.
  - Watch `Pod.status.containerStatuses[*].allocatedResourcesStatus` in `fleet` monitoring (Prometheus/VictoriaMetrics) to alert immediately on ECC/Xid GPU health degradation before Pods enter silent crash loops.
- **`id` & `Launchpad`**: Benefit from stable, isolated inference/media backend capacity without legacy Pod-spec churn thanks to DRA **Extended Resource Support** during the migration window.
- **`Roc` (ROC Arcade)**: Headless GPU rendering, shader validation, and visual golden tests in CI can run safely on leftover/fallback GPUs via Prioritized Lists without competing with interactive homelab workloads.
- **`Super`**: Can surface `ResourceHealthStatus` and per-GPU allocation telemetry directly in homelab/cluster admin dashboards.

## 7. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - Kubernetes `v1.36` (released April 22, 2026) graduated DRA **Prioritized Lists** to Stable and promoted **Extended Resource Support**, **Partitionable Devices**, **Device Taints**, **Device Binding Conditions**, and **Resource Health Status** (`allocatedResourcesStatus`, KEP-4680) to Beta, with Workload `PodGroup` ResourceClaim support in Alpha ([Kubernetes v1.36 Release Blog](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/), [Kubernetes v1.36 DRA Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)).
  - Talos Linux `v1.15` official NVIDIA proprietary documentation requires matching `nonfree-kmod-nvidia-production` and `nvidia-container-toolkit-production` system extensions plus NVIDIA GPU Operator `v26.3.1+` with `driver.enabled=false`, `toolkit.installDir=/var/lib/nvidia`, `cdi.enabled=true`, and `cdi.nriPluginEnabled=true` ([Talos v1.15 NVIDIA Proprietary Docs](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/hardware-and-drivers/nvidia-gpu-proprietary)).
- **Vendor / Practitioner Reports**:
  - ScaleOps' May 2026 `v1.36` lab audit documented 11 bring-up gotchas across DRA, MPS vs. partitionable `ResourceSlice` contracts, and confirmed that `ResourceHealthStatus` exposes health signals while leaving automated remediation to external controllers ([ScaleOps Kubernetes 1.36](https://scaleops.com/blog/kubernetes-1-36/)).
- **Speculation / Open Prototype Work**:
  - End-to-end validation of AMD ROCm DRA drivers alongside NVIDIA DRA drivers on the same Talos `1.15` cluster—and exact latency impact of `DeviceTaintRule` failover during live ComfyUI inference—remains to be tested on the physical Threadripper homelab nodes.

## 8. Primary Citations

1. [Kubernetes v1.36: Haru — Official Release Blog (Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)
2. [Kubernetes v1.36: More Drivers, New Features, and the Next Era of DRA (May 7, 2026)](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)
3. [Talos Linux v1.15 Documentation — NVIDIA GPU (Proprietary Drivers, CDI & NRI)](https://docs.siderolabs.com/talos/v1.15/configure-your-talos-cluster/hardware-and-drivers/nvidia-gpu-proprietary)
4. [Talos Linux v1.14 Documentation — Accelerator System Extensions & Image Factory](https://docs.siderolabs.com/talos/v1.14/configure-your-talos-cluster/hardware-and-drivers/tenstorrent)
5. [ScaleOps — Kubernetes 1.36 Resource Management: What Actually Changed (May 12, 2026)](https://scaleops.com/blog/kubernetes-1-36/)
