# Research Supplement: OpenTelemetry Collector `elasticsearchreceiver`

- **Batch**: `21513-b389` (Track G, cells `G514-G516`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `elasticsearchreceiver` Go package docs: <https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/elasticsearchreceiver>
  - OpenTelemetry Collector Contrib `elasticsearchreceiver` documentation: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/elasticsearchreceiver/documentation.md>

## 1. Architecture and Prerequisites

`elasticsearchreceiver` (metrics stability: beta) scrapes metrics from Elasticsearch 7.9+ clusters via REST API endpoints covering node metadata (`/_nodes`), node statistics (`NodeStats`: `store`, `docs`, `indexing`, `get`, `search`, `merge`, `refresh`, `flush`, `warmer`, `query_cache`, `fielddata`, `translog`, `indexing_pressure`), cluster health/stats (`/_cluster/stats`), and index stats (`/_stats`). When Elasticsearch security features are enabled, the configured credentials require either the `monitor` or `manage` cluster privilege.

## 2. Key Configuration Controls

- **`nodes`** (default `["_all"]`): Node filter for node-level and cluster-level metrics; set to `["_local"]` when running one collector instance per Elasticsearch node, or `[]` to skip node-level scraping.
- **`indices`** (default `["_all"]`): Index filter for index-level metrics; set to `[]` to skip index-level scraping.
- **`skip_cluster_metrics`** (default `false`): Disables cluster-level metric scraping entirely.
- **`cluster_stats_master_only`** and **`index_stats_master_only`** (default `false`): Restrict `/_cluster/stats` and `/_stats` scraping to the collector whose endpoint is the currently elected master node (checked via `/_cluster/state/master_node`), preventing N-way duplicate cluster-wide calls in per-node deployments. Notably, `/_cluster/stats` always queries `_all` nodes even when `nodes: ["_local"]` is set so cluster aggregates remain whole-cluster. During a master election window with no elected master, neither stat set is scraped until a new master is elected.
- **`collection_interval`** (default `10s`) and **`initial_delay`** (default `1s`): Control scraping cadence and startup jitter; larger clusters generally require longer intervals.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the OpenTelemetry Collector Contrib URLs resolve.
