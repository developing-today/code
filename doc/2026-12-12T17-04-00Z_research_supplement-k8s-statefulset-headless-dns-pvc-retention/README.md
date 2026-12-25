# Track F Supplement (F91-F93): Kubernetes StatefulSet Stable DNS, ControllerRevision & PVC Retention

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Kubernetes, Containers & Cloud Infrastructure) -- `F91`, `F92`, `F93`
- **Created**: 2026-12-12T17:04:00Z

## 1. Scope & Motivation

Unlike stateless `Deployment` workloads where Pods are interchangeable,
databases, consensus clusters, and message brokers require deterministic peer
addresses, ordered rollouts, and durable per-replica storage. Kubernetes
`StatefulSet` provides these guarantees via a governing Headless Service,
ordinal Pod identities, `ControllerRevision` snapshots, and configurable
`PersistentVolumeClaim` retention policies.

## 2. Headless Service & Stable Pod DNS Identity (`F91`)

- **Governing Headless Service (`clusterIP: None`)**: A `StatefulSet` binds to
  a Headless Service named in `spec.serviceName`. That service owns the cluster
  subdomain `$(service-name).$(namespace).svc.cluster.local`.
- **Per-Replica DNS A/AAAA & SRV Records**: Each Pod receives a stable ordinal
  name (`$(statefulset-name)-0`, `-1`, ..., `-(N-1)`) and a dedicated DNS entry:
  `$(pod-name).$(service-name).$(namespace).svc.cluster.local`.
- **Peer Discovery Before Readiness**: Setting
  `publishNotReadyAddresses: true` on the governing Headless Service publishes
  DNS records even before a Pod passes its readiness probe -- essential for
  bootstrapping Raft/Paxos or database quorums that need peer DNS resolution
  before becoming ready.

## 3. Pod Management Policy & `ControllerRevision` History (`F92`)

| Field / Resource                        | Default Behavior                                                                                 | Operational Alternative                                                                                                                  |
| --------------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| **`podManagementPolicy: OrderedReady`** | Scales up `0 -> N-1` (waiting for each Pod to be Ready) and terminates `N-1 -> 0` sequentially   | Set `podManagementPolicy: Parallel` to launch/terminate all replicas concurrently when the application handles its own cluster bootstrap |
| **`ControllerRevision`**                | Tracks immutable snapshots of the `StatefulSet` Pod template (`kubectl get controllerrevisions`) | Enables deterministic `RollingUpdate` (with optional `partition` canary gating) and rollbacks without losing ordinal identity            |

## 4. `volumeClaimTemplates` & `persistentVolumeClaimRetentionPolicy` (`F93`)

- **Default PVC Retention**: By default, `PersistentVolumeClaim` objects
  provisioned from `volumeClaimTemplates` are **retained** when a `StatefulSet`
  is scaled down or deleted. This protects stateful data from accidental loss
  during transient scale-downs or controller recreation.
- **Declarative Auto-Deletion (`persistentVolumeClaimRetentionPolicy`)**:
  Operators can configure two independent lifecycle hooks:
  - `whenDeleted: Retain | Delete` -- controls whether PVCs are deleted when
    the `StatefulSet` itself is deleted.
  - `whenScaled: Retain | Delete` -- controls whether PVCs for removed ordinals
    are deleted when `spec.replicas` is decreased.
- **Operational Caution**: Only enable `whenScaled: Delete` for workloads that
  actively rebalance/drain data before scale-down; otherwise, scaling down
  permanently discards replica state.

## 5. Primary References

- Kubernetes Documentation -- StatefulSets (Headless Service DNS, ControllerRevisions, Retention Policy):
  https://kubernetes.io/docs/concepts/workloads/controllers/statefulset/
- Kubernetes API Reference -- `StatefulSetSpec` & `persistentVolumeClaimRetentionPolicy`:
  https://kubernetes.io/docs/reference/generated/kubernetes-api/v1.23/
  | Field / Resource | Default Behavior | Operational Alternative |
  | --- | --- | --- |
  | **`podManagementPolicy: OrderedReady`** | Scales up `0 -> N-1` (waiting for each Pod to be Ready) and terminates `N-1 -> 0` sequentially | Set `podManagementPolicy: Parallel` to launch/terminate all replicas concurrently when the application handles its own cluster bootstrap |
  | **`ControllerRevision`** | Tracks immutable snapshots of the `StatefulSet` Pod template (`kubectl get controllerrevisions`) | Enables deterministic `RollingUpdate` (with optional `partition` canary gating) and rollbacks without losing ordinal identity |
