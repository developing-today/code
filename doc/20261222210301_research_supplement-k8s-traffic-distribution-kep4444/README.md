# Kubernetes KEP-4444: Traffic Distribution for Services (`trafficDistribution`)

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b553` / Track F (`F733-F735`)
- **Primary Sources**:
  - [KEP-4444: Traffic Distribution for Services](https://www.kubernetes.dev/resources/keps/4444/)
  - [Kubernetes API Reference -- Service v1 core (`trafficDistribution`)](https://kubernetes.io/docs/reference/kubernetes-api/core/service-v1/)
  - [Kubernetes v1.33 Release Blog -- Topology Aware Routing with `trafficDistribution: PreferClose`](https://kubernetes.io/blog/2025/04/23/kubernetes-v1-33-release/)

## 1. Motivation and API Surface

KEP-4444 (SIG Network) introduces `spec.trafficDistribution` on `core/v1` `Service` objects to supersede the `service.kubernetes.io/topology-mode` annotation and its deprecated precursor `topologyKeys` (deprecated since Kubernetes 1.21). The field expresses a routing **preference or hint** for the underlying data plane rather than a strict guarantee:

- **Unset (default)**: `kube-proxy` and compatible implementations retain standard equal distribution of traffic across all ready endpoints cluster-wide (potentially across multiple zones or regions).
- **`PreferClose`**: Signals a preference to route traffic to endpoints in the same logical failure domain (zone, matching the well-known `topology.kubernetes.io/zone` label) as the originating client.
- **Forward Compatibility**: A follow-up KEP (KEP-3015) introduces `PreferSameZone` as a more precise alias while preserving `PreferClose` for backward compatibility.

## 2. Control-Plane & EndpointSlice Mechanics

Rather than requiring `kube-proxy` to independently re-implement zone-preference logic from `Service` specs, KEP-4444 reuses the existing **EndpointSlice `hints`** extensibility mechanism:

1. **Hint Population**: When `trafficDistribution: PreferClose` is set, the EndpointSlice controller populates each endpoint's zone hint to match the endpoint's own zone (`topology.kubernetes.io/zone`).
2. **No-Blackhole Fallback**: If a request originates from a zone that currently has no ready Service pods, traffic is NOT blackholed; implementations fall back to forwarding requests to available Service pods in other zones.
3. **Status / Readiness Semantics**: Control-plane conditions distinguish whether the configured `trafficDistribution` value was recognized and parsed (`False` indicates an unsupported or malformed preference) and whether the EndpointSlice controller has generated the corresponding hint configuration for the data plane.

## 3. Operational Trade-Offs

- **Latency and Egress Savings**: Keeping traffic inside the originating zone reduces cross-AZ network latency and cloud inter-zone egress charges.
- **Load Skew Risk**: Unlike `service.kubernetes.io/topology-mode: Auto` (which applies heuristic safeguards against severe zone overload), `PreferClose` prioritizes same-zone endpoints whenever any ready endpoint exists in that zone, so operators must pair it with zone-balanced pod autoscaling or topology spread constraints.
