# Research Supplement: OpenTelemetry Collector Contrib `aerospikereceiver`

- **Batch / Track**: `21513-b515` / Track G (`G682-G684`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/aerospikereceiver

## 1. Purpose and Collection Model

The OpenTelemetry Collector Contrib `aerospikereceiver` scrapes operational metrics from Aerospike Database nodes using the Aerospike Go client over the Aerospike wire/info protocol (default TCP port `3000`). It supports both single-node scraping (targeting only the configured seed endpoint) and cluster-wide discovery when `collect_cluster_metrics` is enabled.

## 2. Configuration Surface

Key receiver configuration options:

- `endpoint` (default `localhost:3000`): Host and port of the target Aerospike node or cluster seed node.
- `collection_interval` (default `60s`): Polling cadence for metric scraping.
- `timeout` (default `20s`): Network and info-command timeout per scrape cycle.
- `collect_cluster_metrics` (default `false`): When `false`, scrapes only the node at `endpoint`. When `true`, discovers and scrapes all active nodes in the cluster via the seed endpoint.
- `username` / `password`: Credentials for Aerospike Enterprise clusters with role-based access control enabled.
- `tls`: Standard OpenTelemetry Collector TLS client settings (`ca_file`, `cert_file`, `key_file`, `insecure`, `insecure_skip_verify`, `server_name_override`).

## 3. Resource Attributes and Key Metrics

Emitted metrics are scoped by resource attributes:

- `aerospike.node.name`: Unique Aerospike node identifier.
- `aerospike.namespace`: Target namespace name for namespace-scoped metrics.

Representative metric families include:

- **Node metrics**: `aerospike.node.connection.count`, `aerospike.node.connection.open`, and `aerospike.node.memory.free`.
- **Namespace metrics**: `aerospike.namespace.memory.usage`, `aerospike.namespace.memory.free`, `aerospike.namespace.disk.available`, `aerospike.namespace.transaction.count`, `aerospike.namespace.scan.count`, and `aerospike.namespace.geo_json.region_query_cells`.

## 4. Operational Notes

- **Avoiding Duplicate Cluster Scrapes**: Enabling `collect_cluster_metrics: true` on a DaemonSet or multi-replica Collector Deployment causes every Collector instance to scrape the entire cluster. Run a single-replica Collector (or use a Target Allocator) for cluster-wide mode, or keep `collect_cluster_metrics: false` when co-locating a Collector agent on each database host.
- **Security and Least Privilege**: On Aerospike Enterprise clusters, provision a dedicated monitoring user with read-only info privileges rather than administrative credentials, and supply credentials via environment variables or secret mounts rather than inline config literals.
