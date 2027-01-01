# Kubernetes v1.38 ("The Lotus of the Heart", Dec 2026): GA Pod-Level Resources & DRA Partitionable Devices, Workload-Aware Scheduling Beta Core, Dynamic Containers, and Upgrade Hardening for Talos & `fleet`

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Series**: `research-library-lane4-b184-v1` (Refs #20785)
- **Date**: 2026-12-29
- **Status**: Living architecture & upgrade synthesis (grounded in the Dec 16, 2026 Kubernetes v1.38.0 release and Dec 28, 2026 v1.35 maintenance transition)

## Executive Summary

Released on **December 16, 2026** (End of Life: **2028-02-28**), **Kubernetes v1.38 ("The Lotus of the Heart")** ships **69 enhancements** (**12 Stable**, **28 Beta**, **29 Alpha**)—just twelve days before **Kubernetes v1.35 ("Timbernetes")** entered Maintenance Mode on **December 28, 2026** (EOL **2027-02-28**).

Whereas v1.37 focused on cleanup and control-plane foundations, v1.38 fundamentally reshapes **how Pods consume CPU, memory, and hardware accelerators**:

1. **Stable (GA) Pod-Level Resources & In-Place Pod-Level Resize** (KEP #2837, KEP #5419): Pods can declare a single shared CPU, memory, and hugepages budget in `spec.resources` and resize it live without recreation (enabled by default on Linux nodes; alters swap semantics on `LimitedSwap` nodes).
2. **Stable (GA) DRA Partitionable Devices** (KEP #4815): `DRAPartitionableDevices` is now locked on, letting GPU and accelerator drivers advertise fractional/partitionable profiles while `kube-scheduler` prevents conflicting overlapping allocations.
3. **Stable (GA) `kubectl` WebSocket Streaming & `kuberc` v1** (KEP #4006, KEP #3104): WebSocket gates for `exec`, `attach`, `cp`, and `port-forward` are locked on; the legacy opt-out env vars (`KUBECTL_REMOTE_COMMAND_WEBSOCKETS`, `KUBECTL_PORT_FORWARD_WEBSOCKETS`) and the deprecated `kuberc` `name` credential-plugin allowlist alias are removed.
4. **Entire Workload-Aware Scheduling (WAS) Core Now Beta** (KEPs #4671, #5710, #5732, #6012, #6089, #5547): Topology-Aware Scheduling (`TopologyAwareWorkloadScheduling`), `CompositePodGroup` (`scheduling.k8s.io/v1beta1`), composable `PlacementGenerate` plugins, `workloadbuilder` validation, and `Job.spec.scheduling` join v1.37's gang scheduling and workload-aware preemption.
5. **High-Impact Alpha & Upgrade Hazards**: **Dynamic Containers** (`DynamicContainers` gate, `pods/dynamic` subresource) allows adding containers to running Pods—drawing security/observability pushback—while **30 removed feature gates** will prevent kubelets or control-plane components from starting if still present in Talos machine configs or Helm values.

---

## 1. Release Lifecycle & Feature Matrix (Dec 2026)

| Release                              | Status (as of Dec 29, 2026)               | Latest Patch            | End of Life  | Key Takeaway for `fleet` / Talos                                                                |
| :----------------------------------- | :---------------------------------------- | :---------------------- | :----------- | :---------------------------------------------------------------------------------------------- |
| **v1.38 ("The Lotus of the Heart")** | Active (Released Dec 16, 2026)            | `1.38.0`                | `2028-02-28` | 69 enhancements (12 GA, 28 Beta, 29 Alpha); target next Talos 1.16+ upgrade wave.               |
| **v1.37 ("Garhwal")**                | Active (Released Aug 26, 2026)            | `1.37.4` (Dec 8, 2026)  | `2027-10-28` | Current production baseline; gang scheduling & WAS preemption Beta.                             |
| **v1.36 ("Haru")**                   | Active                                    | `1.36.8` (Dec 8, 2026)  | `2027-06-28` | Strict IP/CIDR validation default; interim stepping stone.                                      |
| **v1.35 ("Timbernetes")**            | **Maintenance Mode** (since Dec 28, 2026) | `1.35.12` (Dec 8, 2026) | `2027-02-28` | Security-only fixes; any remaining homelab/staging nodes must migrate off v1.35 within 60 days. |

---

## 2. Headline Stable (GA) Graduations

### 2.1 Pod-Level Resources & In-Place Pod-Level Resize (KEP #2837 & KEP #5419)

- **Mechanism**: Instead of over-provisioning every container and sidecar independently, workloads can set a shared `spec.resources` budget for CPU, memory, and hugepages across the Pod, and mutate CPU/memory requests and limits live without tearing down the Pod.
- **Resize Preemption (Beta, on by default)** & **Memory-Backed `emptyDir` Resize (Beta)**: Complement GA Pod-level resize by allowing `kube-scheduler` / kubelet coordination when a live resize requires evicting lower-priority Pods, and enabling live resizing of memory-backed `emptyDir` volumes.
- **Operational Caveat (`LimitedSwap`)**: On Linux nodes configured with `LimitedSwap`, Pod-level resources alter swap allocation behavior—especially for Pods whose Pod-level memory request equals their memory limit. Audit any swap-enabled homelab or `fleet` worker nodes before adopting `spec.resources`.

### 2.2 DRA Partitionable Devices (KEP #4815)

- **Mechanism**: `DRAPartitionableDevices` is GA and locked on. Device drivers (e.g., NVIDIA MIG / GPU slicing, custom NPU/accelerator drivers) advertise mutually exclusive partition configurations of a single physical device; workloads claim either the full device or a partition via DRA `ResourceClaim`, and `kube-scheduler` guarantees conflict-free placement.
- **Why It Matters for `fleet` & Homelab GPUs**: Eliminates brittle static device-plugin pre-slicing on Threadripper / Blackwell GPU nodes, letting ComfyUI, inference pools, and build workers dynamically share physical GPUs alongside `fleet` workloads.

### 2.3 WebSocket Streaming in `kubectl` (KEP #4006) & `kuberc` v1 (KEP #3104)

- **WebSocket Streaming**: API server and kubelet WebSocket gates for `exec`, `attach`, `cp`, and `port-forward` can no longer be disabled. The `KUBECTL_REMOTE_COMMAND_WEBSOCKETS` and `KUBECTL_PORT_FORWARD_WEBSOCKETS` env vars are removed (`kubectl` always attempts WebSockets first and falls back to SPDY when required). CI pipelines or reverse proxies (Envoy Gateway, Cloudflare Tunnel, Traefik) that previously forced SPDY via those env vars must be validated for clean WebSocket upgrade handling.
- **`kuberc` Stable (`kubectl.config.k8s.io/v1`)**: The deprecated `name` field in credential-plugin allowlist entries is dropped; developer laptops and CI runners using `~/.kube/kuberc` must migrate `name:` to `command:`.

---

## 3. Workload-Aware Scheduling (WAS) Core Reaches Full Beta

With v1.38, the entire Workload-Aware Scheduling core—built incrementally since v1.35—is now Beta (opt-in):

- **Topology-Aware Scheduling (`TopologyAwareWorkloadScheduling`, KEP #5732)**: Focuses on predictable large-cluster scheduling performance and introduces **composable `PlacementGenerate` plugins**, where the scheduler runs multiple placement generators independently and intersects their candidate sets (enabling out-of-tree network/storage topology plugins to compose cleanly with built-in topology rules).
- **`CompositePodGroup` (`scheduling.k8s.io/v1beta1`, `CompositePodGroup` gate)**: Populates `status.conditions` on every `CompositePodGroup` in a hierarchy with `CompositePodGroupInitiallyScheduled` and explicit reasons when scheduling stalls.
- **Hardened `workloadbuilder` Library**: Compiles `Workload`, `PodGroup`, and `CompositePodGroup` to `scheduling.k8s.io/v1beta1`; mirrors `kube-apiserver` hierarchy validation (depth/size limits, single `priorityClassName` across the tree) mapped to controller field paths; adds `ValidationInput.OldRoot` for update-time immutability checks; propagates `preemptionPolicy`; and adds UID-derived `GenerateWorkloadName` / `GeneratePodGroupName` to prevent name collisions when owners are recreated.
- **Job Integration (Beta) & Deployment Integration (Alpha)**: `Job` supports `spec.scheduling` directly in Beta; `Deployment` and `ReplicaSet` gain Alpha integration behind `WorkloadWithDeployment` (creating one `PodGroup` per active `ReplicaSet`; gang scheduling on a `Deployment` requires the `Recreate` strategy).

---

## 4. Notable Alpha Additions & the Dynamic Containers Debate

- **Dynamic Containers (`DynamicContainers` gate, `pods/dynamic` subresource)**: Allows adding a regular container to an already-running Pod (accounted as a Pod resize).
  - _Community Criticism & Security Trade-Off_: For over a decade, Kubernetes security admission webhooks, sidecar injectors (Istio/Envoy/SPIFFE), and runtime log/eBPF agents assumed a Pod's container list was immutable after admission. Allowing post-creation container injection breaks admission-once invariants unless policy engines (Kyverno/CEL, admission webhooks) explicitly intercept `pods/dynamic`. Keep `DynamicContainers` **disabled** on production `fleet` clusters until admission/audit tooling catches up.
- **Other High-Signal Alphas**:
  - **EvictionRequest API**: Splits eviction into request and execution phases so workloads can drain gracefully before termination.
  - **OCI Digest-Pinned Seccomp Profiles (KEP #6061)**: Ships seccomp profiles as digest-pinned OCI artifacts rather than baking files onto immutable node OS images—a direct win for immutable **Talos Linux** nodes.
  - **Per-Pod PID Limit**, **Workload-Controlled Swap**, and **In-Place Node Resource Resize** (kubelet picks up node capacity changes on restart without draining; live node resize targeted for v1.39).

---

## 5. Breaking Changes & Pre-Upgrade Checklist for Talos Linux & `fleet`

1. **Audit & Strip 30 Removed Feature Gates (Hard Blocker)**: Thirty feature gates (mostly GA since v1.30–v1.35, including `InPlacePodVerticalScaling`, `NodeSwap`, `DynamicResourceAllocation`, and `NFTablesProxyMode`) are **deleted** in v1.38. Leaving any removed gate in Talos `machine.kubelet.extraArgs`, `cluster.apiServer.extraArgs`, or `cluster.controllerManager.extraArgs` will cause that component to **refuse to start**.
2. **Check `containerd` 1.x Deprecation Clock**: v1.38 kubelets emit `kubelet_cri_losing_support` = `1.39.0` on any node still running `containerd://1.x`. Verify all Talos nodes are on `containerd 2.x` before planning the v1.39 cycle.
3. **Clarification on CRI `cgroupDriver` Fallback (Sneak Peek vs. Final Release)**: Although the Nov 23, 2026 v1.38 Sneak Peek announced that kubelet would refuse to start if the container runtime could not report its `cgroupDriver` via CRI `RuntimeConfig`, **that removal did not ship in v1.38.0** (deferred past v1.38). Still verify CRI `RuntimeConfig` compatibility ahead of v1.39.
4. **Verify Strict IP/CIDR Manifests & `metrics.k8s.io/v1alpha1`**: Reject leading-zero IPv4 (`010.0.0.10`), IPv4-mapped IPv6 (`::ffff:10.1.2.3`), and host-bit-set CIDRs (`172.16.5.4/12`) across manifests/DaemonSets, and remove any lingering `metrics.k8s.io/v1alpha1` clients.
5. **Clean Up CI/Developer `kubectl` Configs**: Remove `KUBECTL_REMOTE_COMMAND_WEBSOCKETS` / `KUBECTL_PORT_FORWARD_WEBSOCKETS` from CI pipelines and rename `name:` -> `command:` in `~/.kube/kuberc` allowlists.

---

## 6. Concrete Relevance to `developing-today/code` (`fleet`, `launchpad`, `super`, Homelab)

- **Shared Pod Budgets for Multi-Container `fleet` & `id` Services**: Use GA `spec.resources` on Pods running an application container + SPIFFE/Envoy/telemetry sidecar so burst CPU/memory can be shared cleanly without over-allocating per-container ceilings, and resize live during traffic spikes.
- **Fractional GPU Sharing on Homelab & `fleet` Workers**: Adopt GA `DRAPartitionableDevices` on Talos 1.15/1.16 GPU nodes to slice GPUs dynamically between ComfyUI/inference and CI/dev workloads without node-level static reconfiguration.
- **OCI Seccomp Profiles on Immutable Talos**: Track KEP #6061 as it progresses from Alpha toward Beta so `fleet` workloads can distribute custom seccomp profiles via OCI registries without rebuilding Talos Image Factory schematics.
- **Guard Against `DynamicContainers` Drift**: Explicitly keep `DynamicContainers` off in Talos cluster configs and ensure Kyverno/CEL admission rules cover `pods/dynamic` before ever opting in.

---

## 7. Related Research in This Catalog

- [Kubernetes 1.35 ("Timbernetes"): In-Place Pod Resize, Gang Scheduling & Ingress-NGINX Phaseout](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
- [Kubernetes 1.36 to 1.38: DRA, CGO-Free Kubelet & Gateway API](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- [Kubernetes 1.36 DRA: Prioritized Lists, Partitionable GPUs & Device Taints](./kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026.md)
- [Kubernetes 1.36 KEP-5419: In-Place Pod-Level Resource Resize & VPA Failure Modes](./kubernetes-136-kep-5419-in-place-pod-level-resource-resize-and-vpa-15-inplaceorrecreate-failure-modes-for-fleet-2026.md)
- [Kubernetes KEP-5732: Topology-Aware Workload Scheduling & `CompositePodGroup`](./kubernetes-kep-5732-topology-aware-workload-scheduling-and-compositepodgroup-2026.md)
- [Kubernetes DRA PodGroup Workload Claims & Kueue Gang Scheduling](./kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026.md)
- [Talos 1.16 Alpha & Omni 1.15.2 (Dec 2026): Image Pull Policy, UKI Disk GUIDs & KVM Isolation](./talos-116-alpha-and-omni-1152-dec-2026-ghsa-f8w3-image-pull-policy-uki-disk-guids-kvm-isolation-and-fips-revert-2026.md)
- [etcd v3.6 to v3.7.5 (Dec 2026): RangeStream, `bbolt` 1.5.1 & Talos Hardening](./etcd-v36-to-v375-2025-2026-rangestream-v3store-bootstrap-bbolt-151-dec-2026-security-fixes-and-talos-k8s-137-hardening-2026.md)

## 8. Primary Sources

- [Kubernetes Official Blog: Kubernetes v1.38: The Lotus of the Heart (Dec 16, 2026)](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/)
- [Kubernetes Official Blog: Kubernetes v1.38: Workload-Aware Scheduling Core Is Now Beta (Dec 17, 2026)](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)
- [Kubernetes Official Release History (v1.38.0 / v1.37.4 / v1.36.8 / v1.35.12)](https://kubernetes.io/releases/)
- [Kubernetes v1.35 Release Status (Maintenance Mode Dec 28, 2026 / EOL Feb 28, 2027)](https://kubernetes.io/releases/1.35/)
- [Kubernetes v1.38 Sneak Peek (Nov 23, 2026)](https://kubernetes.io/blog/2026/11/23/kubernetes-v1-38-sneak-peek/)
- [ScaleOps: Kubernetes 1.38 Breaking Changes and Upgrade Guide (Dec 16, 2026)](https://scaleops.com/blog/kubernetes-1-38/)
- [Kloia: Kubernetes 1.38: What's New, What Can Break, and Why It's Getting Criticized (Dec 18, 2026)](https://www.kloia.com/blog/kubernetes-1.38-whats-new-what-can-break-and-why-its-getting-criticized)
