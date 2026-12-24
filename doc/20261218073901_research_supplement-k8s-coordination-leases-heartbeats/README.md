# Kubernetes `coordination.k8s.io/v1` Leases -- Heartbeats and Leader Election

- **Track / Cells**: Track F (`F445`, `F446`, `F447`)
- **Batch**: `21513-b337` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://kubernetes.io/docs/concepts/architecture/leases/

## 1. Core API Uses

Kubernetes represents distributed locks and liveness signals via `Lease` objects in the `coordination.k8s.io/v1` API group:

- **Node heartbeats**: Each `Node` has a matching `Lease` object in the `kube-node-lease` namespace. The kubelet periodically updates `spec.renewTime` on that lightweight object instead of updating the full `Node` status, allowing the control plane to track node availability at scale.
- **Control-plane leader election**: Components such as `kube-controller-manager` and `kube-scheduler` coordinate active-standby leadership through Lease objects. With `ControllerManagerReleaseLeaderElectionLockOnExit` enabled, `kube-controller-manager` actively releases its lock on graceful exit rather than waiting for the lease TTL to expire, reducing failover latency.
- **API server identity**: Enabled by default since v1.26 (`APIServerIdentity` feature gate), each `kube-apiserver` publishes an identity Lease in `kube-system` labeled `apiserver.kubernetes.io/identity: kube-apiserver`; expired leases from terminated API servers are garbage-collected after 1 hour.

## 2. Custom Workload Coordination

1. Custom controllers and operators can create dedicated `Lease` resources to elect a single active leader among replicas without modifying cluster-scoped objects.
2. Isolate workload lease names and namespaces per controller product so independent operators never contend for the same `Lease` object.
