# Research Supplement: Kubernetes Service `trafficDistribution` (`PreferSameZone` & `PreferSameNode`)

- **Batch**: `21513-b96` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F124`-`F126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes Service locality routing via `.spec.trafficDistribution` from [Kubernetes Service Concepts](https://kubernetes.io/docs/concepts/services-networking/service/), [Virtual IPs and Service Proxies](https://kubernetes.io/docs/reference/networking/virtual-ips/), [Topology Aware Routing](https://kubernetes.io/docs/concepts/services-networking/topology-aware-routing/), and [KEP-4444: Traffic Distribution for Services](https://www.kubernetes.dev/resources/keps/4444/). It clarifies how `trafficDistribution` expresses soft routing preferences via `EndpointSlice` hints rather than hard traffic-policy drops.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Traffic Policies vs `trafficDistribution`

- **Traffic Policies** (`.spec.internalTrafficPolicy`, `.spec.externalTrafficPolicy`) enforce **strict** routing semantics (e.g., `Local` drops traffic if no local endpoint exists).
- **Traffic Distribution** (`.spec.trafficDistribution`) expresses **preferences** for topologically closer endpoints to improve latency, cross-zone egress cost, or reliability without blackholing requests when local endpoints are absent.

### 2.2 Supported Values & Fallback Semantics

- **`PreferSameZone`**: Prefers endpoints in the same `topology.kubernetes.io/zone` as the client. The `EndpointSlice` controller populates zone hints matching each endpoint's zone. If healthy endpoints exist in the client's zone, they receive all traffic originating from that zone; if no endpoints are available in that zone, traffic falls back to cluster-wide endpoints across other zones.
- **`PreferSameNode`**: Prioritizes endpoints running on the **same node** as the client via node-level `EndpointSlice` hints. If the client's node has no available endpoints, the service proxy falls back to same-zone routing, and then cluster-wide if the zone also has none.
- **`PreferClose` (deprecated)**: Legacy alias for `PreferSameZone` retained for backward compatibility (superseded by the clearer `PreferSameZone` naming from KEP-3015).

### 2.3 Precedence & Interaction with Legacy Topology Aware Routing

- If both the legacy annotation `service.kubernetes.io/topology-mode: Auto` and `.spec.trafficDistribution` are set on a Service, **the `topology-mode: Auto` annotation takes precedence**.
- Unlike `topology-mode: Auto` (which dynamically computes proportional allocations and frequently falls back to cluster-wide routing when fewer than 3 endpoints per zone exist -- roughly 50% fallback probability in a 3-zone cluster with <9 endpoints), `trafficDistribution: PreferSameZone` is deterministic: any healthy in-zone endpoint absorbs all in-zone traffic.

## 3. Architecture & Operational Guardrails

| Hazard                                   | Root Cause                                                                                                               | Guardrail                                                                                             |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| Single-zone endpoint overload            | `PreferSameZone` sends 100% of a zone's traffic to its local pods even if that zone has only 1 pod and heavy client skew | Pair `PreferSameZone` with `topologySpreadConstraints` and per-zone capacity monitoring/HPA           |
| Silent override of `trafficDistribution` | Legacy `service.kubernetes.io/topology-mode: Auto` annotation remains on the Service manifest                            | Remove `service.kubernetes.io/topology-mode` before migrating Services to `.spec.trafficDistribution` |
| Deprecated field value in new manifests  | Copying older examples using `trafficDistribution: PreferClose`                                                          | Standardize new manifests on `PreferSameZone` or `PreferSameNode`                                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Service -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/services-networking/service/)
- [Virtual IPs and Service Proxies -- Kubernetes Documentation](https://kubernetes.io/docs/reference/networking/virtual-ips/)
- [Topology Aware Routing -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/services-networking/topology-aware-routing/)
- [KEP-4444: Traffic Distribution for Services -- Kubernetes Contributors](https://www.kubernetes.dev/resources/keps/4444/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Single-zone endpoint overload | `PreferSameZone` sends 100% of a zone's traffic to its local pods even if that zone has only 1 pod and heavy client skew | Pair `PreferSameZone` with `topologySpreadConstraints` and per-zone capacity monitoring/HPA |
  | Silent override of `trafficDistribution` | Legacy `service.kubernetes.io/topology-mode: Auto` annotation remains on the Service manifest | Remove `service.kubernetes.io/topology-mode` before migrating Services to `.spec.trafficDistribution` |
  | Deprecated field value in new manifests | Copying older examples using `trafficDistribution: PreferClose` | Standardize new manifests on `PreferSameZone` or `PreferSameNode` |
