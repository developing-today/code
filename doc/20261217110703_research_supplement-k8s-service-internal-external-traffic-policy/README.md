# Kubernetes `Service` `internalTrafficPolicy` and `externalTrafficPolicy`

- **Batch**: `21513-b296` (`Track F`, cells `F391`-`F393`)
- **Primary Sources**:
  - [Service -- Kubernetes](https://kubernetes.io/docs/concepts/services-networking/service/)
  - [Kubernetes v1.26: Advancements in Kubernetes Traffic Engineering](https://kubernetes.io/blog/2022/12/30/advancements-in-kubernetes-traffic-engineering/)

## 1. `internalTrafficPolicy` (`Cluster` vs. `Local`) (F391)

Graduated to GA in Kubernetes v1.26, `.spec.internalTrafficPolicy` governs how `kube-proxy` routes in-cluster traffic targeting a `Service`:

- `Cluster` (default): Distributes traffic across all ready endpoints cluster-wide regardless of node locality.
- `Local`: Instructs `kube-proxy` to forward internal traffic only to endpoints running on the **same node** as the caller. If no node-local ready endpoint exists, traffic is dropped rather than crossing nodes (making `Local` ideal for DaemonSet-backed node-local services, telemetry agents, or strict zero-hop topologies).

## 2. `externalTrafficPolicy` & Graceful Terminating Endpoints (F392)

`.spec.externalTrafficPolicy` controls routing for external ingress (`NodePort` and `LoadBalancer` Services):

- `Local` preserves client source IPs and avoids an extra inter-node hop by routing external traffic only to endpoints on the receiving node.
- **Graceful draining with `ProxyTerminatingEndpoints`**: Using `EndpointSlice` conditions (`terminating` / `serving`), `kube-proxy` signals the external load balancer to stop sending new connections to a node whose local endpoints are terminating while continuing to forward packets for existing connections until they drain.

## 3. Trade-Offs & Engineering Takeaways (F393)

- **Imbalanced load & blackholing risk**: Setting `internalTrafficPolicy: Local` on non-DaemonSet workloads will blackhole requests originating from nodes without a local Pod; similarly, `externalTrafficPolicy: Local` relies on per-node health-check ports so external load balancers exclude nodes with zero local endpoints.
- **Engineering takeaways for `developing-today/code`**:
  - Use `internalTrafficPolicy: Local` only when every calling node is guaranteed a local endpoint (such as DaemonSets); otherwise prefer topology-aware routing or `Cluster`.
  - Pair `externalTrafficPolicy: Local` with proper readiness probes and graceful termination grace periods so `EndpointSlice` draining completes cleanly during rollouts.

Refs #21513
Refs #18437
Refs #20785
