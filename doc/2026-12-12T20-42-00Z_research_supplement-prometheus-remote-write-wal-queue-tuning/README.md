# Track G Supplement (G100-G102): Prometheus Remote-Write 1.0 Protocol & WAL-Backed Queue Tuning

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry & Diagnostics) -- `G100`, `G101`, `G102`
- **Created**: 2026-12-12T20:42:00Z

## 1. Scope & Motivation

Prometheus Remote-Write streams scraped samples asynchronously from the local
Write-Ahead Log (WAL) to long-term storage or federation endpoints (such as
Thanos, Mimir, or Cortex). Misconfiguring its retry semantics or `queue_config`
parameters commonly causes OOM kills during backend outages or stalls WAL
tailing across all shards.

## 2. Remote-Write 1.0 Wire Contract & Retry Semantics (`G100`)

- **Encoding**: Requests MUST be encoded with Google Protobuf 3 using the
  Remote-Write schema and compressed with Snappy over HTTP POST. Receivers
  SHOULD return an empty response body, and senders MUST ignore response
  bodies.
- **HTTP Status Retry Rules**:

| Receiver HTTP Status        | Sender Behavior                             | Rationale                                                                               |
| --------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------- |
| **`2xx`**                   | Treat write as succeeded; do not retry      | Normal commit path                                                                      |
| **`4xx` (except `429`)**    | **MUST NOT retry**                          | Prevents poison-pill batches or malformed payloads from permanently wedging the queue   |
| **`429 Too Many Requests`** | **MAY retry** (with backoff)                | Signals receiver rate limiting; retrying risks sender lag if the backend cannot keep up |
| **`5xx`**                   | **SHOULD retry** (with exponential backoff) | Transient server-side error; preserves durability during backend restarts or outages    |

## 3. WAL-Backed Queue Architecture & `queue_config` Tuning (`G101`)

Prometheus tails the local WAL, caches a series-ID-to-labels mapping in memory,
and hashes series across dynamically scaled shards:

- **Memory Footprint & Shard Sizing**: Enabling remote write typically adds
  ~25% memory overhead (higher under heavy series churn due to the WAL series
  cache). Per-shard queue memory scales proportionally to:
  `shards * (capacity + max_samples_per_send)`
  With defaults `capacity: 10000` and `max_samples_per_send: 2000`, shard queue
  memory stays under ~2 MB per shard.
- **`capacity` vs WAL Blocking**: `capacity` caps buffered samples per shard
  before blocking reads from the WAL. If any single shard fills and blocks the
  WAL reader, samples cannot be appended to _any_ shard and throughput stops.
  Official tuning guidance recommends setting `capacity` to **3x to 10x**
  `max_samples_per_send` -- large enough to absorb jitter, small enough to
  bound OOM risk and resharding drain time.
- **Dynamic Sharding (`min_shards`, `max_shards`)**: Prometheus scales shard
  count automatically between `min_shards` and `max_shards` based on ingest
  rate and send latency. Raising `min_shards` avoids initial cold-start lag,
  while capping `max_shards` protects memory and prevents overwhelming slow
  remote endpoints during catch-up bursts.
- **Batching & Backoff (`batch_send_deadline`, `min_backoff`, `max_backoff`)**:
  `batch_send_deadline` bounds maximum wait time before flushing a partial
  shard batch; `min_backoff` doubles on consecutive failed requests up to
  `max_backoff` to avoid thundering-herd retries when a backend recovers.

## 4. Operational Diagnostics (`G102`)

- **Lag & Saturation Signals**: Monitor `prometheus_remote_storage_samples_pending`
  alongside CPU and network saturation when a sender falls behind. If memory
  climbs while `max_samples_per_send` or `capacity` is raised, reduce
  `max_shards` proportionally to keep worst-case backlog memory inside the
  container limit.

## 5. Primary References

- Prometheus Specification -- Remote-Write 1.0 Specification:
  https://prometheus.io/docs/specs/prw/remote_write_spec/
- Prometheus Best Practices -- Remote Write Tuning:
  https://prometheus.io/docs/practices/remote_write/
  | Receiver HTTP Status | Sender Behavior | Rationale |
  | --- | --- | --- |
  | **`2xx`** | Treat write as succeeded; do not retry | Normal commit path |
  | **`4xx` (except `429`)** | **MUST NOT retry** | Prevents poison-pill batches or malformed payloads from permanently wedging the queue |
  | **`429 Too Many Requests`** | **MAY retry** (with backoff) | Signals receiver rate limiting; retrying risks sender lag if the backend cannot keep up |
  | **`5xx`** | **SHOULD retry** (with exponential backoff) | Transient server-side error; preserves durability during backend restarts or outages |
  WAL reader, samples cannot be appended to _any_ shard and throughput stops.
