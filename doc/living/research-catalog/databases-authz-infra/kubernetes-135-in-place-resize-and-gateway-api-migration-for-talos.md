---
slug: kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos
title: "Adopting Kubernetes 1.35+ In-Place Pod Resize & Gateway API Migration on Talos Linux Clusters"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-06-26"
related_items:
  - kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md
  - ../software-tools/kubernetes-volumeattributesclass-csi-modify.md
  - ./drbd-935-quorum-witness-and-numa-tuning-for-talos-homelab-starter.md
---

# Adopting `Kubernetes 1.35+` In-Place Pod Resize & `Gateway API` Migration on `Talos Linux` Clusters

## 1. Executive Summary

**Kubernetes `1.35` ("Timbernetes")** graduated **In-Place Pod Vertical Resize (`KEP-1287`)** to **Stable (GA)**—including **live memory limit decreases** and priority-ordered deferred resizes—while Kubernetes SIG Network and the Security Response Committee formally announced the **retirement of `ingress-nginx`** (and `InGate`), urging immediate migration to **Gateway API** ([Kubernetes 1.35 In-Place Pod Resize GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/), [Ingress NGINX Retirement Blog](https://v1-35.docs.kubernetes.io/blog/2025/11/11/ingress-nginx-retirement/)).

For our immutable bare-metal **`Talos Linux`** clusters (which already run pure `cgroup v2`, avoiding the `1.35` `cgroup v1` phase-out cliff), combining **In-Place Pod Resize** on pre-warmed `Super` / ROC Arcade / `id` pods with a clean **`Gateway API`** cutover (via **Cilium Gateway API** or **Envoy Gateway**) eliminates both stateful connection drops during vertical scaling and unmaintained ingress-controller security debt.

## 2. Architecture & State Models

### 2.1 In-Place Pod Resize (`KEP-1287`, GA in `1.35`)

In-Place Pod Resize decouples desired container resources from observed runtime allocation via a dedicated **`resize` subresource** ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)):

| Field / Mechanism                                     | Semantics                                                                                                                      | Operational Guarantee                                                                                                                           |
| :---------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------- |
| `spec.containers[*].resources`                        | Mutable **desired** CPU and memory requests/limits (patched via `/resize` subresource)                                         | Separates RBAC for resizing from full pod-spec mutation                                                                                         |
| `status.containerStatuses[*].resources`               | **Actual** resources currently enforced on the running container's cgroup                                                      | Source of truth for observability and autoscaler feedback loops                                                                                 |
| `resizePolicy` (`NotRequired` vs. `RestartContainer`) | Per-resource restart policy on the container spec                                                                              | Allows CPU/memory to resize live (`NotRequired`) for Rust/Go native binaries while forcing restart for runtimes that ignore live cgroup changes |
| **Memory Limit Decrease (New in `1.35`)**             | Kubelet permits shrinking memory limits if current usage `<` desired limit                                                     | **Best-effort OOM check** (not guaranteed against sudden allocation spikes during resize)                                                       |
| **Priority-Ordered Deferred Resizes**                 | When a node lacks headroom, pending resizes retry in strict order: `PriorityClass` -> `QoS` class -> longest duration deferred | Prevents low-priority batch pods from starving game-server or `id` control-plane resizes                                                        |
| **Pod-Level Resources Resize**                        | Alpha behind feature gate in `1.35`                                                                                            | Keeps multi-container pods bounded as a unit                                                                                                    |

### 2.2 Gateway API Cutover on Talos (`ingress-nginx` Retirement)

SIG Network and the Security Response Committee exhausted efforts to sustain `ingress-nginx` and abandoned `InGate`, moving `ingress-nginx` to retirement and recommending **Gateway API** ([Ingress NGINX Retirement Blog](https://v1-35.docs.kubernetes.io/blog/2025/11/11/ingress-nginx-retirement/)):

| Option on Talos Linux  | Data Plane                                                            | Best Fit on `Fleet` Homelab                                                                                                       | Trade-Off                                                     |
| :--------------------- | :-------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------ |
| **Cilium Gateway API** | eBPF + embedded Envoy inside Cilium CNI                               | Clusters already running Cilium CNI with `kube-proxy` replacement; minimal extra operator footprint                               | Couples Gateway API upgrades to Cilium CNI upgrade cadence    |
| **Envoy Gateway**      | Standalone Envoy Proxy fleet managed by CNCF Envoy Gateway controller | Multi-tenant L7 routing, independent proxy scaling, rich `HTTPRoute` / `GRPCRoute` / `TLSRoute` / `BackendTrafficPolicy` features | Adds a separate controller + proxy Deployment tier to operate |

## 3. History & Evolution

1. **In-Place Pod Resize (`1.27` Alpha -> `1.33` Beta -> `1.35` GA, Dec 19, 2025)**: Stabilized across two years of kubelet/CRI integration; `1.35` lifted the memory-decrease ban, added priority-ordered deferred retry queues, and added dedicated kubelet resize metrics and Pod events ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).
2. **`ingress-nginx` Retirement (Nov 11, 2025 announcement)**: Confirmed both `ingress-nginx` and its planned successor `InGate` would be retired, cementing **Gateway API** as the standard Kubernetes L4/L7 ingress abstraction ([Ingress NGINX Retirement Blog](https://v1-35.docs.kubernetes.io/blog/2025/11/11/ingress-nginx-retirement/)).
3. **Talos Linux Alignment**: Talos's API-driven, SSH-less immutable architecture natively boots on `cgroup v2`, avoiding `1.35`'s `cgroup v1` deprecation disruption while requiring purely declarative `MachineConfig` + Helm/GitOps transitions for CNI and Gateway API.

## 4. Adoption Runbook for Talos Linux Clusters

1. **Enable & Verify In-Place Resize on Pre-Warmed `Super` / ROC Arcade Pods**:
   - Configure explicit `resizePolicy` (`cpu: NotRequired`, `memory: NotRequired`) on Rust (`id`, `Super`, `Fleet` workers) pods; keep `RestartContainer` for JVM/Python containers whose heaps do not shrink dynamically on cgroup updates ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).
   - Use **CPU Startup Boost** (inflate CPU on cold start / JIT / cache warm, then patch `/resize` down once ready) and **Soft-Pause** (shrink idle pre-warmed ROC Arcade pods to minimal CPU/RAM, inflate via `/resize` on first lobby join without dropping WebSocket/QUIC sockets).
   - Grant autoscalers (`VPA` `InPlace` mode or custom `Fleet` controllers) scoped RBAC strictly to `pods/resize` rather than broad `pods` write access.
2. **Execute Zero-Downtime Gateway API Cutover**:
   - Audit all namespaces for `networking.k8s.io/v1` `Ingress` objects (`kubectl get ingress -A`) and `ingress-nginx` annotations (especially WebSocket timeouts, sticky sessions, and TLS passthrough).
   - Stand up **Cilium Gateway API** (if Cilium is already the Talos CNI) or **Envoy Gateway** side-by-side with its own MetalLB/BGP or Cilium L2 LoadBalancer IP.
   - Translate `Ingress` manifests to `Gateway` + `HTTPRoute` / `TLSRoute` (using `ingress2gateway` where helpful, then hand-auditing custom headers/timeouts), validate with canary DNS/VIP traffic, and decommission `ingress-nginx` completely.

## 5. Benchmarks & Operational Characteristics

- **Connection preservation**: Patching `/resize` mutates the container's `cgroup v2` limits in place without terminating PID 1 or resetting TCP/QUIC sockets—eliminating the multi-second reconnect and cold-cache penalties of pod recreation.
- **Deferred-resize ordering**: Under contention on a packed Talos node, `PriorityClass` -> `QoS` -> wait-duration ordering ensures latency-sensitive `id` / `Super` pods reclaim CPU/RAM before background indexing jobs.

## 6. Trade-Offs & Failure Modes

- **Kubelet–Scheduler race conditions**: The Kubernetes `1.35` GA announcement explicitly warns of **known race conditions between kubelet and kube-scheduler** during in-place resizes (e.g., concurrent scheduling and resize capacity accounting), with fixes continuing across subsequent releases ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)). Avoid running nodes at 98%+ memory saturation when relying on bursty upward resizes.
- **Best-effort memory decrease OOM risk**: Shrinking a container's memory limit is checked against instantaneous usage, not peak working set; if a Rust allocator (`jemalloc`/`mimalloc`) holds unpurged dirty pages or spikes during GC/serialization, the kernel OOM-killer can still terminate the container.
- **Runtime blind spots**: Java and Python runtimes do not dynamically adapt heap ceilings to live cgroup memory resizes without restart ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).
- **No automatic preemption yet**: If a Talos node has zero headroom for a high-priority pod's upward resize, Kubernetes `1.35` defers the resize rather than evicting lower-priority pods (preemption-for-resize is still future work).
- **Gateway API CRD & annotation gaps**: Complex `ingress-nginx` Lua/snippet annotations have no 1:1 Gateway API equivalent and must be refactored into explicit Envoy/Cilium policy CRDs or moved into application middleware.

## 7. Cross-Platform, Wasm & Android Implications

- **Zero-drop mobile & browser sessions (`Launchpad` / `Super`)**: Live `/resize` scaling on `Super` game-server and `id` sync pods prevents forced WebSocket/QUIC disconnects for Android `Launchpad` and browser Wasm clients during traffic spikes.
- **Gateway API `TLSRoute` / `GRPCRoute` / HTTP/3**: Standardizing on Envoy or Cilium Gateway API unlocks native HTTP/3 (QUIC), gRPC, and clean TLS passthrough needed by `id` and `iroh-relay` endpoints behind Talos bare-metal VIPs.

## 8. Evidence Classification

### Verified Facts

- In-Place Pod Resize (`KEP-1287`) graduated to Stable (GA) in Kubernetes `1.35` (Dec 19, 2025), enabling mutable CPU/memory via the `resize` subresource, permitting best-effort memory limit decreases, ordering deferred resizes by `PriorityClass` -> `QoS` -> duration deferred, and adding alpha Pod-Level Resource resize plus new kubelet metrics/events ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).
- Kubernetes `1.35` explicitly notes known kubelet–scheduler race conditions under active remediation, lack of automatic preemption for deferred resizes, and lack of restart-free memory resize support in Java and Python runtimes ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).
- SIG Network and the Security Response Committee announced the retirement of `ingress-nginx` (and `InGate`) on November 11, 2025, recommending migration to Gateway API ([Ingress NGINX Retirement Blog](https://v1-35.docs.kubernetes.io/blog/2025/11/11/ingress-nginx-retirement/)).

### Vendor / Project Claims

- SIG Node highlights game servers scaling with player count, pre-warmed workers shrinking while idle, CPU Startup Boost (`AEP-7862`), and agent-sandbox "Soft-Pause" as primary production workloads enabled by `1.35` GA ([Kubernetes 1.35 GA Blog](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).

### Speculation & Open Design Questions

- Choosing between **Cilium Gateway API** (fewer moving parts on a Cilium-native Talos homelab) vs. **Envoy Gateway** (decoupled proxy lifecycle and richer L7 policy CRDs) depends on whether `Fleet` needs independent Envoy data-plane rollouts per tenant; benchmarking both under `Super` WebSocket/QUIC load on Talos is a recommended pre-cutover step.

## 9. Primary Citations

1. [Kubernetes Blog — Kubernetes 1.35: In-Place Pod Resize Graduates to Stable (Dec 19, 2025)](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)
2. [Kubernetes Blog — Ingress NGINX Retirement: What You Need to Know (Nov 11, 2025)](https://v1-35.docs.kubernetes.io/blog/2025/11/11/ingress-nginx-retirement/)
3. [Kubernetes Podcast — Kubernetes 1.35 "Timbernetes", In-Place Pod Resize & VPA](https://www.podcasts-online.org/kubernetes-podcast-from-google-1370049232)

## 10. Concrete Relevance to `developing-today/code`

- **`Fleet` (Talos Linux bare-metal clusters)**: Upgrade to Kubernetes `1.35+`, standardize on **Cilium Gateway API** or **Envoy Gateway** with zero `ingress-nginx` manifests, and configure `PriorityClass` tiers so `id` control-plane and active `Super` game-server pods win deferred `/resize` queues over background CI/indexing workloads. Leave 10–15% node memory headroom to mitigate `1.35`'s kubelet–scheduler resize race window.
- **`Super` & ROC Arcade**: Use the `/resize` subresource to implement "Soft-Pause" for pre-warmed ROC Arcade / `Super` pods (shrinking idle rooms, inflating on player join without dropping connections), verifying Rust allocator memory purge behavior before automating aggressive memory decreases.
- **`id` & `Launchpad`**: Zero-restart vertical scaling on `id-sync` / `iroh-relay` pods plus native Gateway API `TLSRoute`/`HTTPRoute` support directly improves connection stability for mobile `Launchpad` clients.
