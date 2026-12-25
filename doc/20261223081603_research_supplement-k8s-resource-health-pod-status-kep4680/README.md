# Research Supplement: Kubernetes KEP-4680 -- Add Resource Health to Pod Status

- **Batch**: `21513-b575` (`code-producer-seat`)
- **Track / Items**: Track F (`F763-F765`)
- **Primary Source**:
  - Kubernetes Enhancements SIG Node KEP-4680 -- https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4680-add-resource-health-to-pod-status/README.md
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Problem Statement and Motivation

When an allocated hardware device (such as a GPU or specialized accelerator) fails or becomes temporarily unhealthy while assigned to a running Kubernetes Pod, the workload frequently enters `CrashLoopBackOff` or silently stalls without exposing device-level health diagnostics on the Pod object itself. Operators inspecting `kubectl describe pod` and automated remediation controllers previously lacked a standardized API surface linking container failures to underlying allocated-device health.

## 2. API Design: `AllocatedResourcesStatus` in `Pod.Status`

KEP-4680 extends `Pod.Status` (via container-level `AllocatedResourcesStatus`) to surface the health of devices allocated to a Pod. Both traditional Kubernetes Device Plugins and Dynamic Resource Allocation (DRA) plugins integrate with this status reporting path:

- **Bidirectional Health Transitions**: When a plugin reports that an allocated device transitions from healthy to unhealthy, kubelet updates `Pod.Status` accordingly; if the fault is transient and the device recovers, the status transitions back to healthy.
- **Operator & Controller Remediation**: Exposing device health directly on the Pod enables operators (`kubectl describe pod`) to diagnose hardware-induced `CrashLoopBackOff` immediately, and enables custom remediation controllers to react (for example, deleting the affected Pod so its managing ReplicaSet or workload controller reschedules it onto a node with a healthy device).

## 3. Operational Risks and Detection Limits

KEP-4680 highlights an important hardware-visibility limitation: Device Plugins may not detect hardware faults reliably or quickly enough to report an unhealthy status before a Pod with `restartPolicy=Never` terminates. Consequently, consumers of `AllocatedResourcesStatus` must treat reported `Unhealthy` states as strong diagnostic signals while acknowledging that a missing `Unhealthy` report does not guarantee fault-free hardware on fast-failing one-shot Pods.

## 4. Observability and Control-Plane Signals

- **API Server Write Failures**: Failures when kubelet writes updated resource-health status to the API server surface via standard `apiserver_request_total` metrics with non-2xx HTTP status codes.
- **Pod Processing Failures**: Errors encountered while processing device-health updates surface through increased error Events emitted on the affected Pod.

## 5. Control-Plane Specification Takeaways

1. **Decoupled Detection vs. Eviction**: Surfacing device health in `Pod.Status` cleanly separates hardware-fault observation (kubelet + plugins) from workload-specific eviction or rescheduling policy (controllers/operators).
2. **Eventual Consistency Under Short-Lived Pods**: Specs for batch/ML workloads (`restartPolicy=Never`) should account for probe-latency races between container exit and plugin fault detection.
3. **Uniform Plugin Contract**: Modeling both Device Plugin and DRA health updates through the same Pod status surface prevents split observability stacks as clusters migrate to DRA.
