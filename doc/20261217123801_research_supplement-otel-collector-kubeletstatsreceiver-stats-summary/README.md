# OpenTelemetry Collector `kubeletstatsreceiver`: Kubelet `/stats/summary` Scraping, Metric Groups, and SemConv Migration

- **Track / Cells**: Track G (`G394`-`G396`)
- **Batch / Seat**: `21513-b299` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [opentelemetry-collector-contrib: `kubeletstatsreceiver` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/kubeletstatsreceiver/README.md)
  - [opentelemetry-collector-contrib: `kubeletstatsreceiver` documentation.md](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/kubeletstatsreceiver/documentation.md)

## 1. Architecture and Endpoint Access Model

`kubeletstatsreceiver` (stability: `beta` for metrics) runs typically in a DaemonSet OpenTelemetry Collector and polls the local node kubelet `/stats/summary` endpoint to emit node, pod, container, and volume resource metrics into the metrics pipeline.

| Configuration Knob                | Default / Valid Values                                                            | Endpoint & RBAC Impact                                                                                                                               |
| --------------------------------- | --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `metric_groups`                   | Default: `container`, `pod`, `node` (valid: `container`, `pod`, `node`, `volume`) | Controls which `/stats/summary` entity tiers are converted into metrics.                                                                             |
| `extra_metadata_labels`           | Empty by default                                                                  | Triggers additional queries to the kubelet `/pods` endpoint to enrich resource attributes (also required for `{request,limit}_utilization` metrics). |
| `k8s_api_config`                  | Unset by default                                                                  | Enables direct Kubernetes API lookups for persistent-volume metadata and legacy node-capacity calculations; requires matching RBAC permissions.      |
| `collect_all_network_interfaces`  | `false`                                                                           | When `false`, scrapes only the default network interface; setting `true` adds the `interface` attribute and increases cardinality proportionally.    |
| `metrics` / `resource_attributes` | Receiver-defined defaults                                                         | Fine-grained per-metric and per-resource-attribute enable/disable switches.                                                                          |

## 2. Semantic Convention Migration Feature Gates

`kubeletstatsreceiver` manages breaking metric-type migrations between v0 and v1 Kubernetes semantic conventions (for example, `container.memory.available`, `container.memory.rss`, `container.memory.usage`, and `container.memory.working_set`) using two feature gates:

- **`receiver.kubelet_stats.EmitV1K8sConventions`**: Enables emitting the migrated v1 metric definitions whenever the corresponding legacy metric is enabled.
- **`receiver.kubelet_stats.DontEmitV0K8sConventions`**: Suppresses the legacy v0 metric definitions.
- **Non-Coexistence Constraint**: Because migrated v0 and v1 metrics share the same metric name with different types, they cannot be emitted side-by-side; when both gates are disabled only v0 is emitted, and when both are enabled only v1 is emitted.

## 3. Deprecated Node Utilization Metrics and Replacements

The `k8s.{container,pod}.{cpu,memory}.node.utilization` metrics are deprecated because they divide usage by total node capacity rather than allocatable resources. Operators should migrate to the underlying CPU/memory usage metrics (`container.cpu.usage`, `container.cpu.time`, `k8s.node.cpu.time`, memory working set/usage) paired with `k8s.node.allocatable_cpu` or `k8s.node.allocatable_memory`.

## 4. Production Sizing and Cardinality Guardrails

- **Size DaemonSet Limits for Peak Nodes**: Each scrape decodes the entire `/stats/summary` JSON payload on the node, so Collector CPU and memory scale with pod/container density on the largest node, not the cluster average.
- **Avoid Unneeded `/pods` and API Lookups**: Enable `extra_metadata_labels` and `k8s_api_config` only when downstream dashboards explicitly require container request/limit ratios or PV metadata.
- **Bound Network Cardinality**: Keep `collect_all_network_interfaces: false` unless multi-NIC CNI visibility is required, and tune `collection_interval` to balance scrape freshness against kubelet API load.
  | Configuration Knob | Default / Valid Values | Endpoint & RBAC Impact |
  | --- | --- | --- |
  | `metric_groups` | Default: `container`, `pod`, `node` (valid: `container`, `pod`, `node`, `volume`) | Controls which `/stats/summary` entity tiers are converted into metrics. |
  | `extra_metadata_labels` | Empty by default | Triggers additional queries to the kubelet `/pods` endpoint to enrich resource attributes (also required for `{request,limit}_utilization` metrics). |
  | `k8s_api_config` | Unset by default | Enables direct Kubernetes API lookups for persistent-volume metadata and legacy node-capacity calculations; requires matching RBAC permissions. |
  | `collect_all_network_interfaces` | `false` | When `false`, scrapes only the default network interface; setting `true` adds the `interface` attribute and increases cardinality proportionally. |
  | `metrics` / `resource_attributes` | Receiver-defined defaults | Fine-grained per-metric and per-resource-attribute enable/disable switches. |
