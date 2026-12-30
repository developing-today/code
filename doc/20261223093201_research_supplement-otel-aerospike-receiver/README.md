# OpenTelemetry Collector Contrib `aerospikereceiver` Research Supplement

- Story: `developing-today/code#21513` (Track G, cells `G781-G783`; parent `#18437`, epic `#20785`)
- Primary Source: OpenTelemetry Collector Contrib `receiver/aerospikereceiver` (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/aerospikereceiver`)
- Supporting Reference: Aerospike Info Protocol & Metrics Reference (`https://aerospike.com/docs/server/reference/metrics`)

## 1. Purpose and Scrape Mechanism

The OpenTelemetry Collector Contrib `aerospikereceiver` polls one or more Aerospike database nodes using Aerospike's native binary **info protocol** (default TCP port `3000`) and translates node and namespace counters into structured OpenTelemetry metrics defined in `metadata.yaml`.

Unlike HTTP-based scrapers, `aerospikereceiver` opens an Aerospike Go client connection to the configured `endpoint` (`localhost:3000` by default) on each `collection_interval` (default `1m`) and executes info commands (`statistics`, `namespaces`, `namespace/<name>`) to extract cluster health, memory/device utilization, transaction outcomes, and eviction/expiration rates.

## 2. Configuration Surface

| Field                     | Default                  | Semantics                                                                                                                    |
| ------------------------- | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| `endpoint`                | `localhost:3000`         | Seed Aerospike node `<host>:<port>`                                                                                          |
| `username` / `password`   | unset                    | Aerospike Enterprise ACL credentials (injected via env vars, never hardcoded)                                                |
| `collect_cluster_metrics` | `false`                  | When `false`, scrapes only the target `endpoint`; when `true`, discovers and scrapes all peer nodes in the Aerospike cluster |
| `collection_interval`     | `1m`                     | Scrape cadence                                                                                                               |
| `timeout`                 | `20s`                    | Info-command / connection timeout                                                                                            |
| `tls`                     | optional `configtls`     | TLS CA, client cert/key for mTLS, and `server_name_override` (`tlsname` matching Aerospike's cluster TLS name)               |
| `metrics`                 | `metadata.yaml` defaults | Per-metric `enabled: true                                                                                                    | false` overrides |

## 3. Metric Taxonomy

- **Node-Level Metrics (`aerospike.node.*`)**:
  - `aerospike.node.connection.open`: currently open client, fabric, and heartbeat connections.
  - `aerospike.node.memory.free`: percentage of free RAM on the node.
  - `aerospike.node.query.tracked`: active tracked secondary-index queries.
- **Namespace-Level Metrics (`aerospike.namespace.*`)**:
  - `aerospike.namespace.memory.usage` / `aerospike.namespace.disk.available`: RAM and SSD/device capacity pressure per namespace (critical for preventing `stop-writes` triggers).
  - `aerospike.namespace.transaction.count`: read/write/UDF/batch transaction counters broken down by `result` (`success`, `error`, `timeout`, `not_found`, `filtered_out`).
  - `aerospike.namespace.scan.count` & `aerospike.namespace.query.count`: foreground/background scan and query completion states.
  - `aerospike.namespace.evicted` / `aerospike.namespace.expired`: record eviction and TTL expiration rates indicating cache/capacity pressure.
  - `aerospike.namespace.geo_replication.count`: XDR (Cross-Datacenter Replication) ship/success/failure signals when enabled.

## 4. Operational Guardrails

1. **Avoid Double-Scraping (`collect_cluster_metrics`)**: If deploying the collector as a sidecar or DaemonSet on every Aerospike node, keep `collect_cluster_metrics: false` so each collector scrapes only its local node. Enable `collect_cluster_metrics: true` only on a single centralized collector instance (or singleton deployment).
2. **TLS Name Matching**: Aerospike TLS certificates use a cluster `tls-name`; configure `tls.server_name_override` to match the node's `tls-name` rather than disabling certificate verification.
3. **Bounded Cardinality**: Resource attributes are scoped to `aerospike.node.name` and `aerospike.namespace` (typically a handful of namespaces per cluster), avoiding per-set or per-key label explosions.

## 5. Relevance to `developing-today/code`

`aerospikereceiver` provides a concrete blueprint for native-protocol database scrapers in `fleet`/`atlas` telemetry pipelines: explicitly separate single-node sidecar mode from cluster-discovery mode to prevent duplicate counter ingestion, and alert early on namespace `stop-writes` headroom (`memory.usage` / `disk.available`) before write rejections occur.
