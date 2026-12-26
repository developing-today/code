# Research Supplement: Kubernetes `RuntimeClass`, `PodOverhead`, gVisor & Kata Containers

- **Batch**: `21513-b91` (`code-producer-seat`)
- **Track / Cells**: Track F (`F118`-`F120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes `RuntimeClass` (`node.k8s.io/v1`) and sandboxed container runtime isolation from [Kubernetes RuntimeClass Guide -- OneUptime](https://oneuptime.com/blog/post/2026-01-30-kubernetes-runtimeclass/view), [runtimeClassName with gVisor and Kata Containers -- OneUptime](https://oneuptime.com/blog/post/2026-02-09-runtimeclassname-gvisor-kata-containers/view), and [Sandboxed Runtime Architecture -- runr.sh](https://runr.sh/docs/architecture/). It covers CRI handler selection, node scheduling constraints, and `overhead.podFixed` resource accounting.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `RuntimeClass` (`node.k8s.io/v1`) & CRI Handler Mapping

`RuntimeClass` is a **cluster-scoped** resource that lets Pods select an alternative container runtime configuration via `spec.runtimeClassName`. The `handler` field maps to a configured runtime handler in the node's CRI (such as `containerd`):

- **gVisor (`handler: runsc`)**: Runs a user-space application kernel that intercepts and implements Linux system calls without exposing the host kernel directly, trading syscall-heavy throughput for strong kernel isolation without requiring hardware virtualization.
- **Kata Containers (`handler: kata-qemu` or `handler: kata-clh`)**: Launches each Pod inside a lightweight hardware-virtualized microVM with its own guest kernel, requiring hardware virtualization support (`/dev/kvm`) on the worker node.

### 2.2 Scheduling Constraints (`scheduling.nodeSelector` & `tolerations`)

Because sandboxed runtimes are often installed only on dedicated node pools (for example, bare-metal or nested-virtualization nodes providing `/dev/kvm`), `RuntimeClass` supports a `scheduling` block:

- **`scheduling.nodeSelector`**: Merged into the Pod's `nodeSelector` by the `RuntimeClass` admission controller so Pods land exclusively on nodes advertising the required runtime capability.
- **`scheduling.tolerations`**: Appended to the Pod's tolerations so sandboxed workloads can schedule onto tainted isolation pools without requiring every Deployment manifest to repeat pool-specific tolerations.

### 2.3 Pod Overhead Accounting (`overhead.podFixed`)

Sandboxed runtimes consume memory and CPU outside the container's own processes (for example, the gVisor Sentry or the Kata hypervisor/guest kernel):

- **`overhead.podFixed`**: Declares fixed per-Pod resource overhead (for example, `cpu: "250m"` and `memory: "160Mi"` to `"320Mi"` for Kata VM overhead).
- **Scheduler & Kubelet Enforcement**: The Kubernetes admission controller stamps `pod.spec.overhead` from the `RuntimeClass`; `kube-scheduler` adds `podFixed` to container resource requests when scoring nodes, and `kubelet` accounts for it in Pod cgroup limits and node capacity to prevent node OOM and overcommit.

## 3. Cluster Operations & Isolation Guardrails

| Hazard                                              | Root Cause                                                                  | Guardrail                                                                                         |
| --------------------------------------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Pods stuck in `CreateContainerError` on mixed pools | `RuntimeClass` omits `scheduling.nodeSelector` for runtime-capable nodes    | Pair every `RuntimeClass` with a matching `scheduling.nodeSelector` and dedicated node labels     |
| Node OOM kills under dense Kata/gVisor packing      | `overhead.podFixed` omitted, hiding hypervisor/Sentry memory from scheduler | Benchmark per-Pod sandbox footprint and configure `overhead.podFixed` on each `RuntimeClass`      |
| Kata Pods failing on cloud VMs without nested virt  | Node lacks `/dev/kvm` hardware virtualization                               | Label and taint `/dev/kvm`-capable pools separately and target them via `RuntimeClass.scheduling` |
| Unintended fallback to default `runc`               | Workload omits `spec.runtimeClassName` in multi-tenant namespace            | Enforce `runtimeClassName` on untrusted namespaces via Admission Policy / Kyverno / OPA           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Kubernetes RuntimeClass Guide -- OneUptime](https://oneuptime.com/blog/post/2026-01-30-kubernetes-runtimeclass/view)
- [Configuring runtimeClassName with gVisor and Kata Containers -- OneUptime](https://oneuptime.com/blog/post/2026-02-09-runtimeclassname-gvisor-kata-containers/view)
- [Sandboxed Container Runtime Architecture -- runr.sh](https://runr.sh/docs/architecture/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Pods stuck in `CreateContainerError` on mixed pools | `RuntimeClass` omits `scheduling.nodeSelector` for runtime-capable nodes | Pair every `RuntimeClass` with a matching `scheduling.nodeSelector` and dedicated node labels |
  | Node OOM kills under dense Kata/gVisor packing | `overhead.podFixed` omitted, hiding hypervisor/Sentry memory from scheduler | Benchmark per-Pod sandbox footprint and configure `overhead.podFixed` on each `RuntimeClass` |
  | Kata Pods failing on cloud VMs without nested virt | Node lacks `/dev/kvm` hardware virtualization | Label and taint `/dev/kvm`-capable pools separately and target them via `RuntimeClass.scheduling` |
  | Unintended fallback to default `runc` | Workload omits `spec.runtimeClassName` in multi-tenant namespace | Enforce `runtimeClassName` on untrusted namespaces via Admission Policy / Kyverno / OPA |
