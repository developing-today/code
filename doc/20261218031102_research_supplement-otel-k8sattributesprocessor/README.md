# OpenTelemetry Collector `k8sattributesprocessor`

Refs #21513, #18437, #20785

## Primary Source

- [opentelemetry-collector-contrib `k8sattributesprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/k8sattributesprocessor/README.md)

## Purpose & Pipeline Placement

`k8sattributesprocessor` enriches incoming spans, metrics, and logs with Kubernetes Pod, container, and workload metadata by matching telemetry against live cluster state.

- **Pipeline ordering constraint**: When matching by connection IP (`from: connection`), the processor must run **before** any batching (`batchprocessor`) or tail-sampling processor, because those processors strip connection context metadata.

## Pod Association Rules (`pod_association`)

`pod_association` defines an ordered list of association rules evaluated until the first match succeeds:

- Default behavior maps the incoming connection IP to a Pod IP.
- Each association rule contains up to **4** sources; all sources within a single rule must match for that rule to apply.
- Supported source types:
  - `connection`: reads IP from the incoming connection context.
  - `resource_attribute`: looks up a specified semantic-convention resource attribute on the incoming telemetry (essential when telemetry traverses proxies or gateways).

## Metadata Extraction & Defaults

Default resource attributes attached when matched:

- `k8s.namespace.name`
- `k8s.pod.name`
- `k8s.pod.uid`
- `k8s.pod.start_time`

When `k8s.container.name` is present on the resource, additional container and service attributes become available: `container.id` (requires `k8s.container.restart_count` to guarantee exact container ID matching across restarts), `container.image.name`, `container.image.tag`, `container.image.repo_digests` (when populated by the CRI), `service.version`, and `service.instance.id`.

- `otel_annotations` translates `resource.opentelemetry.io/<key>` Pod annotations directly into `<key>` resource attributes.
- Deployment names are derived from ReplicaSet names by trimming the `pod-template-hash` suffix.

## Informer Tuning, RBAC & Scaling

- `watch_sync_period` (default `5m`): informer resync interval; setting `0s` disables periodic resyncs and is recommended on large clusters since Kubernetes watch events already push updates.
- `pod_delete_grace_period` (default `120s`): retains deleted Pod metadata in the lookup cache long enough to enrich delayed telemetry emitted during shutdown.
- **Node scoping**: In DaemonSet/agent deployments, set `filter.node` or `filter.node_from_env_var` so each Collector watches only Pods scheduled on its own node rather than the full cluster.
- **Cluster-scoped RBAC**: Receiving cross-namespace telemetry requires `get`, `watch`, and `list` on `pods` and `namespaces` (and cluster-scoped bindings if reading node/namespace labels, annotations, or `k8s.cluster.uid`).
- **Kubelet polling bounds**: When querying kubelet `/pods`, `kubelet.poll_interval` trades freshness against load, `kubelet.request_timeout` (default `10s`) prevents stalled polls from blocking shutdown, `kubelet.allow_insecure_http` is required for plaintext HTTP, and `auth_type: kubeConfig` routes through the API server node proxy.
