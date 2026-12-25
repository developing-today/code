# Research Supplement: Kubernetes Node-Pressure Eviction

- **Batch**: `21513-b355` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F469`-`F471`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Node-pressure Eviction_ -- https://kubernetes.io/docs/concepts/scheduling-eviction/node-pressure-eviction/

## 1. Eviction Signals and Soft vs. Hard Thresholds (F469)

Node-pressure eviction is performed locally by the `kubelet` to reclaim non-compressible node resources (memory, disk space, inodes, PIDs) before kernel OOM or filesystem exhaustion destabilizes the node:

- **Standard Eviction Signals**:
  - `memory.available` (derived from cgroupfs `memory.working_set_bytes`, NOT raw `free` memory)
  - `nodefs.available` and `nodefs.inodesFree` (kubelet root filesystem holding `/var/lib/kubelet`, logs, emptyDir)
  - `imagefs.available` and `imagefs.inodesFree` (container runtime image/writable-layer filesystem)
  - `pid.available` (Linux process IDs remaining)
- **Hard vs. Soft Thresholds**:
  - **Hard (`--eviction-hard`)**: Immediate termination (`terminationGracePeriodSeconds` ignored / `0s`) as soon as a signal drops below threshold (default Linux thresholds include `memory.available<100Mi`, `nodefs.available<10%`, `imagefs.available<15%`, `nodefs.inodesFree<5%`).
  - **Soft (`--eviction-soft`)**: Requires the condition to persist continuously for `--eviction-soft-grace-period` before evicting Pods with a graceful termination capped by `--eviction-max-pod-grace-period`.
- **Oscillation Damping**: `--eviction-pressure-transition-period` (default `5m`) prevents the kubelet from rapidly toggling `MemoryPressure` / `DiskPressure` / `PIDPressure` Node conditions (and their corresponding `NoSchedule` taints) when usage hovers near a threshold.

## 2. Pod Selection Ranking and PDB Independence (F470)

When reclaiming a starved resource (e.g., `memory.available`), the kubelet ranks Pods in strict order so the least critical and highest over-request consumers are evicted first:

1. **Usage vs. Requests**: `BestEffort` and `Burstable` Pods whose usage **exceeds** their resource requests are evicted before `Guaranteed` Pods and `Burstable` Pods staying within requests.
2. **Priority Tie-Breaker**: Among Pods exceeding requests, eviction orders by lowest `PriorityClass` (`priority`) first, then by the largest amount of starved resource consumed above its request.
3. **`Guaranteed` & Within-Request `Burstable` Pods**: Evicted last, ordered by lowest `PriorityClass` (note: system daemons / static Pods with `system-node-critical` priority are protected).
4. **No `PodDisruptionBudget` Enforcement**: Node-pressure eviction is an involuntary emergency kubelet action and intentionally **bypasses `PodDisruptionBudget` (`PDB`)** and `terminationGracePeriodSeconds` (under hard eviction) to protect node stability.

## 3. Node Conditions, Minimum Reclaim, and Spec-Gen Invariants (F471)

- **Minimum Reclaim (`--eviction-minimum-reclaim`)**: Forces the kubelet to continue evicting Pods until at least the configured headroom is freed above the threshold, avoiding repeated single-Pod eviction churn.
- **Kubelet Eviction Test Targets**:
  1. Verify `BestEffort` Pod is evicted before a `Guaranteed` Pod of equal or higher priority under `memory.available` pressure.
  2. Verify `Burstable` Pod consuming memory above its `requests.memory` is ranked for eviction ahead of a `Burstable` Pod staying below its request.
  3. Verify `evictionHard` triggers immediate Pod termination without honoring `PodDisruptionBudget` (`minAvailable`).
  4. Verify Node condition `MemoryPressure=True` adds taint `node.kubernetes.io/memory-pressure:NoSchedule` and remains set for at least `evictionPressureTransitionPeriod`.
- **Primary Source**: Kubernetes Documentation, *Node-pressure Eviction* -- https://kubernetes.io/docs/concepts/scheduling-eviction/node-pressure-eviction/
