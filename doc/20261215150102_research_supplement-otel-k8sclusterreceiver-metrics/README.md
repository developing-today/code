# OpenTelemetry Collector `k8sclusterreceiver`: Cluster Singleton Architecture, Leader Election, and Opt-In Resource Metrics

- **Batch**: `21513-b211` (Track G, items `G277`-`G279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [OpenTelemetry Collector Contrib -- Kubernetes Cluster Receiver README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/k8sclusterreceiver/README.md)

## 1. Cluster-Wide Watch Model and Singleton Deployment (`G277`)

Unlike `kubeletstatsreceiver` (which runs per node as a DaemonSet), the Kubernetes Cluster Receiver (`k8s_cluster`) watches cluster-level object state and entity events directly from the Kubernetes API server.

- **Single active instance**: Only one active instance should monitor a cluster at any time to prevent duplicate cluster-wide metrics.
- **High availability via `k8s_leader_elector`**: Referencing a `k8s_leader_elector` extension allows running multiple Collector replicas while guaranteeing that only the current lease leader actively collects and emits telemetry.
- **Emission cadence**: Although the receiver continuously watches Kubernetes API updates, metrics are emitted every `collection_interval` (default `60s`), while periodic full metadata refreshes run every `metadata_collection_interval` (default `5m`; set to `0` to disable periodic refreshes while retaining change-driven updates).

## 2. Node Conditions, Allocatable Resources, and Container Opt-Ins (`G278`)

| Setting                               | Default          | Behavior                                                                                                                    |
| ------------------------------------- | ---------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `auth_type`                           | `serviceAccount` | Supports `serviceAccount`, `kubeConfig`, or `none`.                                                                         |
| `distribution`                        | `kubernetes`     | `kubernetes` or `openshift` (adds OpenShift-specific metrics).                                                              |
| `node_conditions_to_report`           | `[Ready]`        | Emits one metric per listed node condition (for example, `k8s.node.condition_ready`, `k8s.node.condition_memory_pressure`). |
| `allocatable_types_to_report`         | `[]`             | Opt-in list from `cpu`, `memory`, `ephemeral-storage`, `pods`; empty emits no allocatable metrics.                          |
| `collect_sidecar_container_metrics`   | `false`          | Opt-in metrics/entities for native sidecar init containers (`restartPolicy: Always`).                                       |
| `collect_all_init_container_metrics`  | `false`          | Opt-in metrics/entities for all init containers.                                                                            |
| `collect_ephemeral_container_metrics` | `false`          | Opt-in metrics/entities for debug/ephemeral containers.                                                                     |

## 3. Namespace Scoping and RBAC Minimization (`G279`)

- Setting `namespaces` (superseding deprecated singular `namespace`) restricts watches to listed namespaces so the Collector can operate with namespace-scoped `Role` / `RoleBinding` permissions rather than cluster-wide `ClusterRole` read access.
- **Cluster-resource exclusion**: When `namespaces` is non-empty, cluster-scoped objects (`Nodes`, `Namespaces`, and `ClusterResourceQuotas`) are not observed.

## 4. Deployment Verification Checklist

- Pair multi-replica `k8s_cluster` deployments with `k8s_leader_elector` to prevent duplicate series.
- Explicitly configure `allocatable_types_to_report` (e.g., `[cpu, memory]`) and desired `node_conditions_to_report` if capacity or pressure alerts depend on them.
  | Setting | Default | Behavior |
  | --- | --- | --- |
  | `auth_type` | `serviceAccount` | Supports `serviceAccount`, `kubeConfig`, or `none`. |
  | `distribution` | `kubernetes` | `kubernetes` or `openshift` (adds OpenShift-specific metrics). |
  | `node_conditions_to_report` | `[Ready]` | Emits one metric per listed node condition (for example, `k8s.node.condition_ready`, `k8s.node.condition_memory_pressure`). |
  | `allocatable_types_to_report` | `[]` | Opt-in list from `cpu`, `memory`, `ephemeral-storage`, `pods`; empty emits no allocatable metrics. |
  | `collect_sidecar_container_metrics` | `false` | Opt-in metrics/entities for native sidecar init containers (`restartPolicy: Always`). |
  | `collect_all_init_container_metrics` | `false` | Opt-in metrics/entities for all init containers. |
  | `collect_ephemeral_container_metrics` | `false` | Opt-in metrics/entities for debug/ephemeral containers. |
