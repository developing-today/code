# Research Supplement: Kubernetes `EndpointSlice` (`discovery.k8s.io/v1`)

- **Batch**: `21513-b217` (`code-producer-seat`)
- **Track / Tasks**: Track F (`F286`, `F287`, `F288`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes API Reference, `EndpointSlice` (`discovery.k8s.io/v1`): https://kubernetes.io/docs/reference/kubernetes-api/discovery/endpoint-slice-v1/
  - Kubernetes Concepts, _EndpointSlices_: https://kubernetes.io/docs/concepts/services-networking/endpoint-slices/

## 1. Scalability Model and Sharding Limits (F286)

Stable since Kubernetes 1.21 and serving as the primary source of truth for `kube-proxy`, `EndpointSlice` (`discovery.k8s.io/v1`) replaces the monolithic `Endpoints` object by sharding a Service's backend endpoints across bounded slice objects:

- **Default controller target**: ~100 endpoints per slice (configurable via `kube-controller-manager` flag `--max-endpoints-per-slice`).
- **Hard API ceilings**: At most **1000 endpoints** and **100 ports** per `EndpointSlice` object.
- **Address list bounds**: Each endpoint entry carries between 1 and 100 canonical `addresses` (the built-in controller emits 1 address per endpoint).

### Immutable `addressType` and Dual-Stack Services

`addressType` is required and **immutable after creation**, taking one of three values:

- `IPv4`
- `IPv6`
- `FQDN`

Dual-stack Kubernetes Services receive separate `EndpointSlice` objects for `IPv4` and `IPv6` backends rather than mixing address families in a single slice.

## 2. Endpoint Conditions (`ready`, `serving`, `terminating`) (F287)

Each endpoint's `conditions` struct exposes three boolean fields (`serving` and `terminating` stabilized in Kubernetes v1.26):

| Condition     | Semantics                                                                                                                                                | Proxy Routing Implication                                                                                            |
| :------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------- |
| `serving`     | Mirrors the backing Pod's `Ready` condition (`nil` is interpreted as `true`). Remains `true` during graceful termination as long as the Pod stays ready. | Indicates whether the endpoint can actively handle traffic, including in-flight or fallback traffic during shutdown. |
| `terminating` | Set to `true` once the backing Pod has a deletion timestamp.                                                                                             | Signals that the endpoint is draining and should not receive new traffic under normal steady state.                  |
| `ready`       | Effectively `serving && !terminating` (always `true` when `Service.spec.publishNotReadyAddresses: true`).                                                | Primary eligibility flag for normal load-balancing pools.                                                            |

### Graceful Rolling-Update Fallback

Because `serving` and `terminating` are tracked independently of `ready`, proxies can route to `serving && terminating` endpoints when **all** available endpoints for a Service are terminating, preventing unnecessary traffic drops during rolling updates or scale-down transitions.

## 3. Ownership Labels and Topology Fields (F288)

### Linking and Controller Ownership

- **`kubernetes.io/service-name`**: Associates an `EndpointSlice` with its parent Kubernetes `Service`.
- **`endpointslice.kubernetes.io/managed-by`**: Identifies the controller responsible for reconciling the slice. The built-in controller sets this label to `endpointslice-controller.k8s.io` and ignores slices managed by custom or service-mesh controllers, preventing reconciliation conflicts.

### Topology-Aware Routing Metadata

Per-endpoint topology fields enable zone-aware and node-local traffic steering without querying Pod objects directly:

- `nodeName`: Name of the Kubernetes Node hosting the endpoint.
- `zone`: Failure-domain zone where the endpoint resides.
- `hints.forZones`: Explicit zone consumption hints populated by Topology Aware Routing to keep traffic local when capacity is balanced.

## 4. Implementation Checklist for Spec-Gen Tooling

- Treat `addressType` as immutable in generated schemas and reconciliation diffs; recreate the slice if an address family changes.
- Enforce API validation ceilings of 1000 endpoints and 100 ports per slice, and default controller sharding to 100 endpoints.
- Preserve `endpointslice.kubernetes.io/managed-by` filtering so built-in and custom controllers never overwrite each other's slices.
- Implement proxy fallback logic that prefers `ready == true` endpoints and falls back to `serving == true && terminating == true` when no `ready` endpoints exist.
