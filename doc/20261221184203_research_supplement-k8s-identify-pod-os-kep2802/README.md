# Research Supplement: Kubernetes KEP-2802 -- Identify Pod OS (`spec.os.name`)

- **Batch / Cell**: `21513-b503` / Track F (`F667-F669`)
- **Primary Reference**: Kubernetes Enhancement Proposal KEP-2802: Identify Pod OS (`https://github.com/kubernetes/enhancements/tree/master/keps/sig-node/2802-identify-pod-os`) and Kubernetes Pod OS documentation (`https://kubernetes.io/docs/concepts/scheduling-eviction/assign-pod-node/#pod-os`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and API Surface

Prior to KEP-2802, Kubernetes had no authoritative, first-class field on `PodSpec` identifying whether a Pod targeted Linux or Windows; clusters relied on conventions such as `nodeSelector: {"kubernetes.io/os": "windows"}`, which admission controllers and security engines could not reliably inspect.

KEP-2802 introduced the optional `PodOS` struct on `PodSpec`:

```yaml
spec:
  os:
    name: linux # or windows
```

- **Allowed values**: `"linux"` or `"windows"` (`v1.Linux`, `v1.Windows`).
- **Immutability**: Once `spec.os.name` is set on a Pod, it is immutable for the lifetime of the Pod.
- **Graduation**: Alpha in Kubernetes v1.23 (`IdentifyPodOS` feature gate), Beta (enabled by default) in v1.24, and Stable (GA) in v1.25.

## 2. API Validation and OS-Specific Field Enforcement

When `spec.os.name` is explicitly set, the API server enforces OS compatibility at Pod creation:

- **`spec.os.name: windows`**: Rejects Linux-only fields such as `securityContext.seLinuxOptions`, `securityContext.seccompProfile`, `securityContext.appArmorProfile`, `hostIPC`, `hostPID`, and `hostUsers: false` (and container-level `capabilities`, `privileged`, `procMount`, `readOnlyRootFilesystem`, `runAsGroup`).
- **`spec.os.name: linux`**: Rejects Windows-only fields such as `securityContext.windowsOptions` (`gmsaCredentialSpec`, `gmsaCredentialSpecName`, `runAsUserName`, `hostProcess`) and `hostProcess` containers.

## 3. Scheduling, Kubelet, and Pod Security Admission

- **Scheduling**: Setting `spec.os.name` does **not** automatically inject a `nodeSelector` for `kubernetes.io/os`. Workload authors should still specify `nodeSelector: {"kubernetes.io/os": "<os>"}` (or node affinity) so the scheduler places the Pod on a matching node.
- **Kubelet enforcement**: If a Pod with `spec.os.name` is scheduled onto a node whose OS does not match, kubelet rejects admission of the Pod on that node rather than attempting to start incompatible containers.
- **Pod Security Admission (PSA)**: Under the `restricted` Pod Security Standard, specifying `spec.os.name: windows` allows PSA to exempt Linux-only requirements (such as `seccompProfile` and dropping `ALL` Linux capabilities), preventing false rejections on mixed-OS clusters.

## 4. Operational Guidance

- Always pair `spec.os.name` with `nodeSelector: {"kubernetes.io/os": "linux" | "windows"}` in mixed-OS clusters to prevent scheduling mismatches that surface only at kubelet admission.
- In multi-tenant clusters running Pod Security Admission (`restricted`), explicitly set `spec.os.name` on every Windows workload so OS-aware policy exemptions apply deterministically.
