# Research Supplement: Kubernetes `EndpointSlice` Sharding, Conditions & Topology Hints

- **Batch**: `21513-b105` (`code-producer-seat`)
- **Track / Cells**: Track F (`F136`-`F138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the design and operational semantics of the `discovery.k8s.io/v1` `EndpointSlice` API from the [Kubernetes EndpointSlices Concept Guide](https://kubernetes.io/docs/concepts/services-networking/endpoint-slices/) and the [Kubernetes EndpointSlice v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/discovery/endpoint-slice-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Sharding & Address-Type Isolation

- **Bounded Slice Size**: Unlike the monolithic `Endpoints` object (which rewrote and broadcast every pod IP on every single pod transition), the EndpointSlice controller shards endpoints into slices capped at **100 endpoints by default**, configurable via `kube-controller-manager`'s `--max-endpoints-per-slice` flag up to a hard API maximum of **1000 endpoints** per slice (and at most **100 ports** per slice).
- **Immutable `addressType`**: Each `EndpointSlice` carries a single immutable `addressType` (`IPv4` or `IPv6` for Service-backed slices). Dual-stack Services therefore always produce separate `IPv4` and `IPv6` EndpointSlice objects.

### 2.2 Three Endpoint Conditions (`serving`, `terminating`, `ready`)

Stable since Kubernetes v1.26, `EndpointConditions` decouples readiness from graceful shutdown:

- **`serving`**: Mirrors the Pod's `Ready` condition (willing and able to handle traffic). A `nil` value is interpreted as `true`.
- **`terminating`**: Set to `true` as soon as the Pod receives a `deletionTimestamp` (before containers exit). A `nil` value is interpreted as `false`.
- **`ready`**: Shortcut equivalent to `serving && !terminating` (unless overridden, e.g., via `publishNotReadyAddresses`).
- **Graceful-Shutdown Fallback**: Service proxies (`kube-proxy`) normally exclude `terminating` endpoints for new connections so draining pods finish cleanly, but **fall back to routing to `serving && terminating` endpoints if all available endpoints for a Service are terminating**, preventing total blackholing during rolling updates.

### 2.3 Topology Hints (`hints.forZones` and `hints.forNodes`)

Each endpoint can carry `EndpointHints` containing `forZones` (up to 8 zone entries) and `forNodes` (up to 8 node entries), guiding topology-aware consumers (`kube-proxy` or ingress controllers) to keep traffic local to a zone or node while preserving safe fallback when hints are absent.

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                                | Guardrail                                                                                                                             |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| Watch-fanout storm on large Services                | Consuming legacy monolithic `Endpoints` instead of sharded `EndpointSlice` objects        | Migrate custom controllers and service meshes to watch `discovery.k8s.io/v1` `EndpointSlice` filtered by `kubernetes.io/service-name` |
| Rolling-update 503s when all pods enter termination | Custom proxy only checks `conditions.ready` and ignores `serving && terminating` fallback | Implement the standard fallback: prefer `ready`, but route to `serving && terminating` if zero `ready` endpoints remain               |
| Dual-stack routing blind spots                      | Assuming a single slice holds both IPv4 and IPv6 addresses                                | Iterate across all slices for a Service grouped by `addressType` (`IPv4` and `IPv6`)                                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [EndpointSlices -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/services-networking/endpoint-slices/)
- [EndpointSlice v1 API Reference -- Kubernetes Documentation](https://kubernetes.io/docs/reference/kubernetes-api/discovery/endpoint-slice-v1/)
