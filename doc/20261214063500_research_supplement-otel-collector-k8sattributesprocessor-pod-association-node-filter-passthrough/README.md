# Research Supplement: OpenTelemetry Collector `k8sattributesprocessor` -- Pod Association, Node Filtering & `passthrough`

- **Batch**: `21513-b146` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G190`-`G192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes metadata enrichment in OpenTelemetry Collector's `k8sattributesprocessor` -- ordered `pod_association` rules, node-local informer filtering (`filter.node_from_env_var`), `passthrough` mode for agent-to-gateway topologies, informer rate/grace defaults, and RBAC scoping -- from the official [OpenTelemetry Collector Contrib `k8sattributesprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/k8sattributesprocessor/README.md).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `pod_association` Matching & `passthrough` Mode

- **Ordered First-Match Rules**: `pod_association` accepts an ordered list of association rules evaluated until the first rule matches. Each rule holds up to **4 sources**, and **all** sources within a single rule must match for that association to apply. By default, the processor matches the incoming connection IP against known Pod IPs.
- **Two-Tier `passthrough` Mode**: Setting `passthrough: true` on node-local agent Collectors tags telemetry with the incoming Pod IP **without querying the Kubernetes API server**, allowing a downstream gateway Collector to perform centralized metadata lookup and enrichment.
- **Kubelet Mode (Experimental)**: Direct HTTPS `/pods` polling against the local kubelet requires `filter.node`, `filter.node_from_env_var`, or `kubelet.endpoint`, plus kubelet authorization to read `/pods` and a trusted kubelet serving certificate (while namespace/node/workload metadata may still use API server informers).

### 2.2 Node Filtering, Informer Defaults & RBAC

- **Large-Cluster Memory Guard (`filter.node_from_env_var`)**: Without a node filter, every DaemonSet agent watches all Pods across the entire cluster, wasting memory and API server bandwidth. Injecting the node name via the Downward API (e.g., `KUBE_NODE_NAME`) and setting `filter.node_from_env_var: KUBE_NODE_NAME` restricts each agent to watching only Pods on its own node.
- **Key Top-Level Defaults**:
  - `auth_type`: `serviceAccount` (`none` | `serviceAccount` | `kubeConfig`)
  - `kube_api_qps` / `kube_api_burst`: `5` / `10` (raise when client-side throttling warnings appear)
  - `wait_for_metadata` / `wait_for_metadata_timeout`: `false` / `10s`
  - `watch_sync_period`: `5m` (`0s` disables periodic resync)
  - `pod_delete_grace_period`: `120s` (retains deleted Pod metadata in cache briefly so trailing spans/logs still enrich)
- **RBAC**: Cross-namespace enrichment requires `get`, `watch`, and `list` on `pods` and `namespaces` (and additional resources when extracting workload metadata such as `k8s.deployment.*`, where Deployment names derive from ReplicaSet names by trimming the `pod-template-hash` suffix).

## 3. Architecture & Operational Guardrails

| Hazard                                                         | Root Cause                                                                                            | Guardrail                                                                                                                                          |
| -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Collector OOMKill and API server watch storm on large clusters | Running `k8sattributesprocessor` on a DaemonSet without `filter.node_from_env_var`                    | Always inject `spec.nodeName` via Downward API and set `filter.node_from_env_var` on node-level agents (or use `passthrough: true` with a gateway) |
| Missing Pod attributes behind a proxy or NAT                   | Relying solely on default connection-IP matching when a proxy rewrites the source IP                  | Configure explicit `pod_association` rules matching `resource_attribute` (`k8s.pod.ip`, `k8s.pod.uid`) before falling back to `connection`         |
| Unenriched telemetry right after Collector startup or Pod exit | Leaving `wait_for_metadata: false` during startup bursts or setting `pod_delete_grace_period` too low | Enable `wait_for_metadata: true` with a bounded timeout and keep `pod_delete_grace_period` >= exporter batch flush interval                        |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [OpenTelemetry Collector `k8sattributesprocessor` README -- GitHub](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/k8sattributesprocessor/README.md)
