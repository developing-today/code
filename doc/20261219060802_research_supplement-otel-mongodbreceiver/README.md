# Research Supplement: OpenTelemetry Collector `mongodbreceiver` (G505-G507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b382` / `G505-G507` (Track G)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, `receiver/mongodbreceiver/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/mongodbreceiver/README.md
  - OpenTelemetry Collector Contrib, `receiver/mongodbreceiver/documentation.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/mongodbreceiver/documentation.md

## 1. Topology Modes, Connection Schemes, and Authentication

`mongodbreceiver` collects database and server telemetry via MongoDB's `dbStats` and `serverStatus` commands using the Go MongoDB driver (`collection_interval`, default `1m`; `initial_delay`, default `1s`):

- **Deployment Topologies**: Supports standalone `mongod`, replica sets (listing `mongod` member endpoints), and sharded clusters (listing `mongos` hosts; sharded shards are not auto-discovered).
- **Schemes (`mongodb` vs. `mongodb+srv`)**: Defaults to `mongodb`. When using `mongodb+srv` (for example, MongoDB Atlas), exactly one host must be specified, and connections to discovered replica-set members automatically require TLS.
- **Authentication**: Passes `auth_mechanism` (`SCRAM-SHA-1`, `SCRAM-SHA-256`, `MONGODB-X509`, `GSSAPI`, `MONGODB-AWS`), `auth_source` (typically `admin`), and `auth_mechanism_properties` directly to the Go driver. Metrics requiring cluster-wide inspection need the `clusterMonitor` role; without it, enabled cluster metrics emit authorization errors on each scrape rather than silently skipping.

## 2. Replica-Set Discovery, Query Samples, and Top Queries

- **Query Samples (`db.server.query_sample`)**: For replica sets, the receiver discovers members and opens a direct connection to each member to collect `$currentOp` samples (bounded by `max_rows_per_query`, default `100`), reporting each member under its own `server.address` and `server.port`.
- **Top Slow Queries (`db.server.top_query`)**: Collects slow queries from `system.profile` (when profiling is enabled) or falls back to the diagnostic log ring buffer (`getLog`) from the configured host.

## 3. Architecture and Verification Notes

- Never sum `mongodb.replica_set.member.count` across scraped replica-set members in dashboards or alerts, because every member reports the full replica set's total member count.
- On managed MongoDB tiers that restrict `clusterMonitor`, explicitly disable cluster-level metrics in `receivers.mongodb.metrics` so scrape error logs do not flood the collector.
