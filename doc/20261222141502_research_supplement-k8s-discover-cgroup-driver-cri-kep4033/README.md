# Research Supplement: Kubernetes KEP-4033 -- Discover cgroup Driver from CRI

- **Batch**: `21513-b539` (`code-producer-seat`)
- **Track / Cells**: Track F (`F715-F717`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes KEP-4033, _Discover cgroup driver from CRI_: <https://www.kubernetes.dev/resources/keps/4033/>
  - Tracking Enhancement Issue (`kubernetes/enhancements#4033`): <https://github.com/kubernetes/enhancements/issues/4033>
  - Kubernetes v1.34 Release Blog: <https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/>

## 1. Problem Statement and Motivation

Historically, Kubernetes node administrators had to manually keep the `cgroupDriver` (`systemd` vs. `cgroupfs`) synchronized between the container runtime (such as `containerd` or `CRI-O`) and `kubelet` (`KubeletConfiguration.cgroupDriver` or `--cgroup-driver`). A mismatch causes subtle node instability, duplicated cgroup hierarchies, and resource accounting failures under memory or CPU pressure. KEP-4033 eliminates this dual-configuration hazard by making the Container Runtime Interface (CRI) the single source of truth.

## 2. CRI API and Kubelet Startup Flow

- **CRI Extension**: KEP-4033 adds the `RuntimeConfig` RPC to the CRI `RuntimeService` gRPC interface, allowing `kubelet` to query runtime-level configuration (including the active cgroup driver) during node bootstrap.
- **Automatic Alignment**: When enabled, `kubelet` calls `RuntimeConfig` at startup and adopts the cgroup driver reported by the container runtime instead of relying on static kubelet configuration.
- **Backward-Compatible Fallback**: During the transition window, if an older CRI runtime does not implement `RuntimeConfig` (returning `Unimplemented` or omitting the field), `kubelet` falls back to its configured `cgroupDriver` value so upgrades on mixed fleets do not break.

## 3. Graduation Timeline and Runtime Prerequisites

| Stage       | Milestone / Highlights                                                                                               |
| ----------- | -------------------------------------------------------------------------------------------------------------------- |
| Alpha       | Introduced in Kubernetes v1.28 (`kubernetes#118770`) behind a feature gate.                                          |
| Beta        | Promoted to Beta (`kubernetes#125828`) with expanded documentation and CRI runtime adoption.                         |
| GA (Stable) | Graduated to Stable in Kubernetes v1.34 (`kubernetes#133157`), adding observability for out-of-support CRI versions. |

- **Minimum CRI Runtime Versions**: Full support requires **containerd v2.0+** or **CRI-O v1.28+**.
- **Deprecation Path**: After GA, `KubeletConfiguration.cgroupDriver` and `--cgroup-driver` enter the Kubernetes deprecation cycle. Once the fallback path is removed in a future release (tracked toward v1.38 in KEP-4033), `kubelet` will refuse to start (`NotReady` / bootstrap fatal error) if the CRI runtime does not report its cgroup driver.

## 4. Observability and Upgrade Operations

- **Metric**: `kubelet_cri_losing_support` (referenced in KEP-4033 PRR as `cri_losing_support`) flags nodes running legacy CRI runtimes (such as containerd 1.x) that lack `RuntimeConfig` cgroup-driver reporting.
- **Verification**: Operators can inspect active kubelet configuration via `/api/v1/nodes/<node>/proxy/configz` and alert on `kubelet_cri_losing_support` before upgrading control planes and node pools.
- **Rollback Safety**: Rolling back to static configuration only re-exposes risk if the node's kubelet and CRI runtime disagree on `cgroupDriver`; upgrading containerd to 2.0+ or CRI-O to 1.28+ first ensures clean forward and backward transitions.

## 5. Primary References

- Kubernetes Contributors, _KEP-4033: Discover cgroup driver from CRI_: <https://www.kubernetes.dev/resources/keps/4033/>
- GitHub, _kubernetes/enhancements #4033_: <https://github.com/kubernetes/enhancements/issues/4033>
- Kubernetes Blog, _Kubernetes v1.34: Of Wind & Will_ (August 2025): <https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/>
