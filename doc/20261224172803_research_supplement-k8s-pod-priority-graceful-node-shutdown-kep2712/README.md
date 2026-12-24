# Research Supplement: Kubernetes KEP-2712 -- Pod Priority Based Graceful Node Shutdown

- **Batch**: `21513-b641` (`code-producer-seat`)
- **Track / Cells**: Track F (`F847-F849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - KEP-2712 specification summary: https://www.kubernetes.dev/resources/keps/2712/
  - Kubernetes Official Documentation -- Node Shutdowns: https://kubernetes.io/docs/concepts/cluster-administration/node-shutdown/
  - Kubernetes Enhancements tracking issue `#2712`: https://github.com/kubernetes/enhancements/issues/2712

## Overview

KEP-2712 extends Kubernetes Graceful Node Shutdown (originally two-phase: regular pods then critical pods via `shutdownGracePeriod` and `shutdownGracePeriodCriticalPods`) so the kubelet can terminate pods in ordered, configurable priority tiers during a planned node shutdown.

## Configuration & Ordering Semantics

- **Feature Gate**: Controlled by `GracefulNodeShutdownBasedOnPodPriority` alongside `GracefulNodeShutdown` (on Linux; Windows graceful node shutdown is separately gated via `WindowsGracefulNodeShutdown`).
- **KubeletConfiguration Field**: `shutdownGracePeriodByPodPriority` accepts a slice of `{priority, shutdownGracePeriodSeconds}` entries (ordered by numeric `PriorityClass` value).
- **Tiered Termination Behavior**:
  - During node shutdown, the kubelet stops accepting new pods (even those already bound to the node) and terminates running pods in ascending priority order (lowest priority tier first, highest priority tier last).
  - Each tier receives up to its configured `shutdownGracePeriodSeconds` window before the kubelet proceeds to the next higher-priority tier.
  - Administrators do not need to list every `PriorityClass` value explicitly; pods whose priority falls between configured thresholds are grouped into the appropriate tier, and default/unset priority `0` pods terminate first when configured at priority `0`.
- **Observability**: The kubelet emits `graceful_shutdown_start_time_seconds` and `graceful_shutdown_end_time_seconds` metrics under the kubelet subsystem to monitor shutdown timing and completion.

## Operational Trade-offs

1. **Mutually exclusive configuration styles**: `shutdownGracePeriodByPodPriority` replaces the coarse two-bucket `shutdownGracePeriod` / `shutdownGracePeriodCriticalPods` model for fine-grained multi-tier workloads (e.g., batch jobs -> stateless apps -> stateful databases -> cluster-critical daemons).
2. **Host inhibitor budget**: The sum of `shutdownGracePeriodSeconds` across configured priority tiers must fit within the underlying OS/systemd shutdown inhibitor delay (such as `InhibitDelayMaxSec`) so the host does not hard-kill higher-priority pods before their tier completes.

## Applicability to `developing-today/code`

When designing cluster-node lifecycle controllers, kubelet configuration validators, or workload priority policies in `developing-today/code`, align tiered shutdown budgets with KEP-2712's `shutdownGracePeriodByPodPriority` ordering and host inhibitor limits.
