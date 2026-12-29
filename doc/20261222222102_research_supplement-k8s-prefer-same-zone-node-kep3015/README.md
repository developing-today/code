# Research Supplement: Kubernetes KEP-3015 -- PreferSameZone and PreferSameNode Traffic Distribution

- Batch: `21513-b555` (Track F, items `F736-F738`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - Kubernetes Enhancement Proposal 3015: `https://www.kubernetes.dev/resources/keps/3015/`
  - Kubernetes v1.34 Sneak Peek (Kubernetes Blog, July 28, 2025): `https://kubernetes.io/blog/2025/07/28/kubernetes-v1-34-sneak-peek/`

## 1. Motivation and Graduation Lifecycle

KEP-3015 refines `Service.spec.trafficDistribution` (originally introduced with `PreferClose` in KEP-4444) by replacing the ambiguous `PreferClose` value with explicit, self-documenting locality policies: `PreferSameZone` and `PreferSameNode`.

- **Alpha**: Kubernetes v1.33
- **Beta**: Kubernetes v1.34
- **Stable (GA)**: Kubernetes v1.35

Operators previously faced ambiguity around what "close" meant in `PreferClose` and lacked a built-in way to express strict node-local preference with automatic fallback to remote endpoints when no local endpoint is ready (unlike `internalTrafficPolicy: Local`, which drops traffic if no local pod exists).

## 2. Traffic Distribution Values and Semantics

1. **`PreferSameZone`**:
   - Backward-compatible replacement for the deprecated `PreferClose` value.
   - Instructs the EndpointSlice controller to populate `forZones` hints so service proxies prefer endpoints in the same availability zone as the client, falling back to endpoints in other zones when same-zone endpoints are unavailable or overloaded.
2. **`PreferSameNode`**:
   - Instructs the EndpointSlice controller to populate `forNodes` hints alongside `forZones` hints on EndpointSlice entries.
   - Service proxies (such as `kube-proxy` or CNI dataplanes) route traffic preferentially to ready endpoints running on the same Kubernetes node as the originating pod.
   - If no ready endpoints exist on the local node, traffic automatically falls back to remote endpoints (preferring same-zone endpoints where `forZones` hints apply) rather than blackholing requests.

## 3. Contrast with `internalTrafficPolicy: Local`

| Policy                                | Same-Node Preference | Behavior When No Local Ready Endpoint Exists | Hint Mechanism                              |
| ------------------------------------- | -------------------- | -------------------------------------------- | ------------------------------------------- |
| `internalTrafficPolicy: Local`        | Strict (local only)  | Drops / fails traffic                        | Direct node filtering (no remote fallback)  |
| `trafficDistribution: PreferSameNode` | Preferential         | Falls back to remote endpoints               | EndpointSlice `forNodes` + `forZones` hints |
| `trafficDistribution: PreferSameZone` | Zone-scoped          | Falls back across zones                      | EndpointSlice `forZones` hints              |

## 4. Operational Trade-offs and Capacity Considerations

- **Hot-Spotting Risk**: Under `PreferSameNode`, uneven client pod placement can concentrate disproportionate load on a single local replica even when other nodes have idle capacity. Workloads using `PreferSameNode` should either run as DaemonSets, use topology spread constraints, or monitor per-pod saturation closely.
- **Migration from `PreferClose`**: Manifests specifying `PreferClose` should be migrated to `PreferSameZone` to eliminate deprecation warnings while preserving identical zone-preference routing semantics.
- **Cross-AZ Egress and Tail Latency**: Combining `PreferSameNode` for node-colocated caches or sidecar-like DaemonSet services (e.g., local telemetry collectors or read-through caches) minimizes both intra-cluster network hops and cross-zone transfer costs without sacrificing availability during rolling restarts.

## 5. Engineering Relevance for `developing-today/code`

- **Fleet and Cluster Service Manifests**: DaemonSet-backed observability collectors and local caching layers in `fleet` deployments benefit from `PreferSameNode` so pods hit their local node collector during steady state while gracefully failing over during node upgrades.
- **Upgrade Hygiene**: Audit Helm charts and Kustomize overlays for legacy `PreferClose` strings and plan clean cutover to `PreferSameZone` on Kubernetes v1.34+ clusters.
