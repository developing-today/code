# Research Supplement: OpenTelemetry Collector `k8sattributesprocessor`

- **Track / Cells**: Track G (`G343`-`G345`)
- **Batch**: `21513-b260`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

The OpenTelemetry Collector Contrib `k8sattributesprocessor` enriches spans, metrics, and logs with Kubernetes Pod, Namespace, Node, and Workload metadata (such as `k8s.pod.name`, `k8s.pod.uid`, `k8s.namespace.name`, `k8s.deployment.name`, and custom labels/annotations). Correct production deployment depends on three core controls: ordered `pod_association` matching rules, DaemonSet node-scoped API watch filtering (`filter.node_from_env_var`), and the `passthrough` mode for two-tier agent-to-gateway topologies.

## 2. Core Configuration Mechanics

1. **Ordered `pod_association` Rules**:
   - Rules are evaluated sequentially until the first association matches; each association can combine up to 4 sources (all sources within an association must match).
   - Default behavior maps the incoming connection IP to `k8s.pod.ip`. When telemetry traverses proxies or DaemonSet log tailers, explicit `resource_attribute` rules (matching `k8s.pod.ip`, `k8s.pod.uid`, or `k8s.pod.name` + `k8s.namespace.name`) are required.
2. **Metadata Extraction and Owner-Chain Resolution**:
   - `extract.metadata` populates semantic convention attributes; `extract.labels` and `extract.annotations` support regex capture from `pod`, `namespace`, and `node` objects, and `otel_annotations` translates `resource.opentelemetry.io/<key>` annotations automatically.
   - `k8s.deployment.name` is derived from the owning ReplicaSet name (trimming the `pod-template-hash` suffix), requiring RBAC read access to `replicasets` even if `k8s.replicaset.name` is not explicitly extracted.
   - Similarly, `k8s.cronjob.name` can be derived heuristically from Job names without starting a Job informer unless Job-level metadata is requested.
3. **API-Server Watch Scaling Controls**:
   - **DaemonSet Node Filtering**: Inject `KUBE_NODE_NAME` via the Downward API and set `filter.node_from_env_var: KUBE_NODE_NAME`. Without this filter, every DaemonSet collector watches all Pods cluster-wide, causing severe memory and API-server watch amplification on large clusters.
   - **Two-Tier `passthrough: true` Mode**: Node agents run with `passthrough: true` (annotating incoming telemetry with client Pod IP only, making zero Kubernetes API calls) and forward to a central Gateway Collector running with `passthrough: false` that centralizes API-server watches.
   - **Experimental Node-Local Kubelet Source**: Optionally polls the node-local kubelet `https://<node>:10250/pods` endpoint instead of the API server pod informer (requires kubelet authn/authz permission on `/pods` and accepts polling lag).

## 3. RBAC Pitfalls

- Cluster-wide enrichment requires a `ClusterRole` with `get`, `watch`, and `list` on `pods` and `namespaces` (plus `replicasets` for `k8s.deployment.name`, and cluster-scoped access for `k8s.cluster.uid`).

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216171203_research_supplement-otel-k8sattributesprocessor-pod-association-passthrough/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- OpenTelemetry Collector Contrib `k8sattributesprocessor` README: `https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/k8sattributesprocessor/README.md`
- `pod_association.go` source reference: `https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/k8sattributesprocessor/pod_association.go`
- Pydantic Logfire Kubernetes OTel Collector architecture guide: `https://pydantic.dev/docs/logfire/guides/otel-collector/kubernetes-monitoring/custom-collector/`
