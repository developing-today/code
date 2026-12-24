# Kubernetes KEP-6003: Configurable Sync Period for HorizontalPodAutoscaler

- **Batch / Cell**: `21513-b630` / Track F (`F832-F834`)
- **Primary Source**: [KEP-6003: Configurable sync period for HPA](https://www.kubernetes.dev/resources/keps/6003/)
- **Feature Gate**: `HPAConfigurableSyncPeriod` (Alpha target in Kubernetes v1.38; implementation PR `kubernetes/kubernetes#138222`)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Motivation: Breaking the Global Sync-Period Trade-Off

Historically, `kube-controller-manager` reconciles every `HorizontalPodAutoscaler` (HPA) in a cluster on a single global sync interval (`--horizontal-pod-autoscaler-sync-period`, default 15 seconds). That cluster-wide knob forces an awkward compromise:

- Latency-sensitive or bursty workloads (such as inference or request-queue consumers) benefit from faster metric polling and quicker scaling reactions than 15 seconds.
- Slow-moving or batch workloads with expensive external metrics APIs prefer longer reconciliation intervals to cut API server and metrics-adapter load.

KEP-6003 complements KEP-4951 (per-HPA configurable tolerance) by introducing a per-HPA **`syncPeriodSeconds`** field on `autoscaling/v2` `HorizontalPodAutoscaler` objects behind the `HPAConfigurableSyncPeriod` feature gate.

## 2. Workqueue Deduplication and Noisy-Neighbor Risks

| Operational Aspect         | Design Behavior in KEP-6003                                                                                                                                                                  |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Workqueue Deduplication    | The HPA controller workqueue keeps at most **one pending entry per HPA**, ensuring a fast-syncing HPA cannot accumulate a growing backlog of duplicate queue items if reconciliation lags.   |
| Cross-HPA Queue Contention | If many HPAs configure very short sync periods, worker saturation can delay reconciliation for all other HPAs on the controller, including those using the default cluster-wide sync period. |
| Observability Signals      | Cluster operators must monitor HPA controller workqueue depth, queue wait latency, and external/custom metrics API QPS when enabling short per-HPA sync periods.                             |

## 3. Audit and Governance Checklist

1. **Feature Gate Verification**: Confirm `HPAConfigurableSyncPeriod` is enabled on `kube-apiserver` and `kube-controller-manager` before deploying manifests setting `syncPeriodSeconds`.
2. **Admission Guardrails**: In multi-tenant clusters, pair per-HPA sync periods with validating admission policies (CEL) enforcing a sane minimum `syncPeriodSeconds` floor so tenants cannot starve the shared HPA workqueue or overload custom metrics adapters.
3. **Metric Freshness Alignment**: Setting `syncPeriodSeconds` shorter than the underlying metrics-server or Prometheus scrape interval yields redundant reconciliations over stale samples.

## 4. References

- [KEP-6003: Configurable sync period for HPA](https://www.kubernetes.dev/resources/keps/6003/)
