# Research Supplement: Kubernetes `Service` (`v1`) -- `externalTrafficPolicy: Local` vs. `Cluster` & `healthCheckNodePort`

- **Batch**: `21513-b143` (`code-producer-seat`)
- **Track / Cells**: Track F (`F187`-`F189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes `v1` `Service` external traffic routing semantics -- specifically `spec.externalTrafficPolicy` (`Cluster` vs. `Local`), client source IP preservation, node-local packet dropping, and `spec.healthCheckNodePort` -- from the official [Kubernetes Create an External Load Balancer guide](https://kubernetes.io/docs/tasks/access-application-cluster/create-external-load-balancer/) and [Service v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/service-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `externalTrafficPolicy: Cluster` (Default) vs. `Local`

- **`Cluster` (Default)**: Routes external traffic arriving on a node (`NodePort`, `ExternalIP`, or `LoadBalancer`) across cluster-wide endpoints. This delivers balanced load spreading across all Pods, but **obscures the original client source IP** (via SNAT/masquerading) and may incur a **second network hop** to another node.
- **`Local`**: Configures the node proxy to forward external traffic **only to endpoints running on the same node** without masquerading the client source IP, eliminating the second cross-node hop. Any external traffic arriving at a node with **zero local endpoints is dropped**.
- **Load-Spreading Trade-Off**: Because external load balancers typically distribute connections evenly per healthy node rather than per Pod count on each node, `externalTrafficPolicy: Local` risks **imbalanced traffic spreading** when Pod replicas are distributed unevenly across nodes.

### 2.2 `spec.healthCheckNodePort`

- **Scope**: Applies strictly when `spec.type: LoadBalancer` and `spec.externalTrafficPolicy: Local`.
- **Automatic vs. Explicit Allocation**: Exposes a dedicated health-check NodePort (auto-allocated from the cluster's NodePort range if omitted) that external cloud load balancers probe to determine which nodes currently host at least one ready local endpoint, removing empty nodes from the load balancer's target pool.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                                                | Guardrail                                                                                                                                  |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Blackholed external requests on nodes without Pods     | Setting `externalTrafficPolicy: Local` behind a static/unhealthy-unaware L4 balancer or `NodePort` without health probing | Pair `externalTrafficPolicy: Local` with a `LoadBalancer` probing `spec.healthCheckNodePort` (or run ingress controllers as a `DaemonSet`) |
| Hot Pods / uneven CPU utilization under `Local` policy | Node A runs 1 Pod while Node B runs 3 Pods, yet the external LB splits traffic 50/50 per node                             | Use `topologySpreadConstraints` (`topologyKey: kubernetes.io/hostname`) or a `DaemonSet` so ready endpoints spread uniformly across nodes  |
| Loss of client IP for rate limiting / geo-allowlists   | Leaving default `externalTrafficPolicy: Cluster` on L4 `LoadBalancer` Services                                            | Enable `externalTrafficPolicy: Local` (or L7 Proxy Protocol / trusted `X-Forwarded-For` at the edge) when original client IPs are required |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Create an External Load Balancer -- Kubernetes Documentation](https://kubernetes.io/docs/tasks/access-application-cluster/create-external-load-balancer/)
- [Service (`v1`) -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/service-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Blackholed external requests on nodes without Pods | Setting `externalTrafficPolicy: Local` behind a static/unhealthy-unaware L4 balancer or `NodePort` without health probing | Pair `externalTrafficPolicy: Local` with a `LoadBalancer` probing `spec.healthCheckNodePort` (or run ingress controllers as a `DaemonSet`) |
  | Hot Pods / uneven CPU utilization under `Local` policy | Node A runs 1 Pod while Node B runs 3 Pods, yet the external LB splits traffic 50/50 per node | Use `topologySpreadConstraints` (`topologyKey: kubernetes.io/hostname`) or a `DaemonSet` so ready endpoints spread uniformly across nodes |
  | Loss of client IP for rate limiting / geo-allowlists | Leaving default `externalTrafficPolicy: Cluster` on L4 `LoadBalancer` Services | Enable `externalTrafficPolicy: Local` (or L7 Proxy Protocol / trusted `X-Forwarded-For` at the edge) when original client IPs are required |
