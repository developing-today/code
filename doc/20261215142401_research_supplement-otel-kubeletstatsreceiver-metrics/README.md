# OpenTelemetry Collector `kubeletstatsreceiver`: Metric Groups, Auth Modes, and Semantic Convention Gates

- **Batch**: `21513-b209` (Track G, items `G274`-`G276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Source**: [OpenTelemetry Collector Contrib -- Kubelet Stats Receiver README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/kubeletstatsreceiver/README.md)

## 1. Scraping Architecture and `metric_groups` (`G274`)

The Kubelet Stats Receiver (stability: `beta` for metrics) pulls node, pod, container, and volume resource metrics from a kubelet's `/stats/summary` API endpoint and emits them into the Collector metric pipeline.

- **Metric groups**: Valid values for `metric_groups` are `container`, `pod`, `node`, and `volume`. By default, `container`, `pod`, and `node` are collected (`volume` is opt-in). Setting `metric_groups` explicitly restricts collection to only the listed groups.
- **Extra metadata labels**: By default, resource attributes come from `/stats/summary`; optional `extra_metadata_labels` queries additional kubelet endpoints to enrich emitted metric resources.
- **Single-scraper invariant**: Deploy the Collector as a DaemonSet where each Collector scrapes only its local node (`${env:K8S_NODE_NAME}:10250`); multiple Collectors scraping the same kubelet produce duplicate telemetry.

## 2. Authentication Modes and Endpoint Resolution (`G275`)

| `auth_type`      | Connection / Endpoint Semantics                                                         | Operational Caveat                                                                                                  |
| ---------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `serviceAccount` | Uses the pod's default service account token against the secure kubelet port (`10250`). | Standard DaemonSet mode; pair with explicit CA verification rather than `insecure_skip_verify: true` in production. |
| `tls`            | Authenticates via client certificate (`ca_file`, `cert_file`, `key_file`).              | Requires valid kubelet server cert chain unless TLS verification is disabled.                                       |
| `kubeConfig`     | Proxies through the Kubernetes API server; `endpoint` must specify the node name.       | No hostname fallback when `endpoint` is omitted.                                                                    |
| `none`           | Unauthenticated HTTP fallback (port `10255` when endpoint omitted).                     | Deprecated read-only port; disabled by default in modern Kubernetes distributions.                                  |

- When `endpoint` is omitted under `tls`, `serviceAccount`, or `none`, the receiver falls back to the Collector's hostname (which resolves to the node's network namespace if `hostNetwork` is enabled).

## 3. Semantic Convention Migration Feature Gates (`G276`)

The receiver migrates metrics to release-candidate Kubernetes and container Semantic Conventions via paired alpha feature gates (both disabled by default):

- `receiver.kubelet_stats.EmitV1K8sConventions`: Enables new convention versions for migrated metrics whenever their legacy versions are enabled.
- `receiver.kubelet_stats.DontEmitV0K8sConventions`: Suppresses legacy v0 versions. Because legacy and v1 versions share metric names with differing types, enabling `DontEmitV0K8sConventions` **requires** `EmitV1K8sConventions` to be enabled as well -- otherwise Collector startup fails because neither version would be emitted.

## 4. Deployment Verification Checklist

- Confirm `auth_type: serviceAccount` and port `10250` with verified CA bundles rather than deprecated port `10255` or `insecure_skip_verify: true`.
- Explicitly include `volume` in `metric_groups` if PVC utilization telemetry is required.
