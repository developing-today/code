# Research Supplement: Kubernetes `coordination.k8s.io/v1` `Lease` API -- Node Heartbeats & Leader Election

- **Batch**: `21513-b109` (`code-producer-seat`)
- **Track / Cells**: Track F (`F142`-`F144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the `coordination.k8s.io/v1` `Lease` resource used for node heartbeats, API server identity, and component/workload leader election from the [Kubernetes Leases Documentation](https://kubernetes.io/docs/concepts/architecture/leases/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Lightweight Coordination Primitives (`coordination.k8s.io/v1`)

A `Lease` is a minimal API object in `coordination.k8s.io/v1` designed for high-frequency updates in etcd without rewriting large `Node` or `ConfigMap` objects. Core spec fields include:

- **`holderIdentity`**: Identifier of the current lease holder.
- **`leaseDurationSeconds`**: Duration for which the holder's lease remains valid without renewal.
- **`acquireTime` / `renewTime`**: Timestamps recording initial acquisition and the latest heartbeat renewal.
- **`leaseTransitions`**: Counter tracking how many leadership handoffs have occurred.

### 2.2 Built-In Control-Plane Uses

- **Node Heartbeats (`kube-node-lease`)**: Each kubelet periodically updates `spec.renewTime` on its node's `Lease` object; the control plane inspects that timestamp to determine node availability with far lower API/etcd overhead than full `Node` status updates.
- **Component Leader Election & Fast Failover**: Control-plane components (such as `kube-controller-manager` and `kube-scheduler`) use `Lease` objects to elect a single active leader. With `ControllerManagerReleaseLeaderElectionLockOnExit` enabled, `kube-controller-manager` actively releases its lease on graceful exit rather than forcing standby replicas to wait for `leaseDurationSeconds` to expire.
- **API Server Identity**: Each `kube-apiserver` maintains a `Lease` in `kube-system` labeled `apiserver.kubernetes.io/identity: kube-apiserver`; expired leases from terminated API servers are garbage-collected by surviving API servers after 1 hour.

### 2.3 Custom Workload Leader Election

Custom controllers and operators define their own `Lease` objects so multiple replicas can run in active-standby HA mode while guaranteeing only the current lease holder executes mutating reconciliation loops.

## 3. Architecture & Operational Guardrails

| Hazard                                                              | Root Cause                                                                                                                | Guardrail                                                                                                                                         |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Slow failover during rolling restarts of active-standby controllers | Exiting leader drops process without releasing its `Lease`, forcing peers to wait out the full `leaseDurationSeconds` TTL | Configure graceful shutdown to release the `Lease` on `SIGTERM` (mirroring `ControllerManagerReleaseLeaderElectionLockOnExit`)                    |
| Split-brain reconciliation during API server latency spikes         | Controller continues mutating resources after losing its lease renewal deadline                                           | Cancel the leader context immediately when renewal fails before `leaseDurationSeconds` elapses and step down cleanly                              |
| Excessive etcd write load from heartbeat tuning                     | Setting `leaseDurationSeconds` and renew intervals aggressively low across hundreds of controllers                        | Keep renewal intervals well-spaced relative to `leaseDurationSeconds` and use dedicated `Lease` objects rather than `ConfigMap`/`Endpoints` locks |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Leases -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/architecture/leases/)
