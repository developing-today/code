# Research Supplement: Time-Series Compression, High-Cardinality Guardrails, and Rollups (Track B: B46-B48)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track B (B46 delta-of-delta timestamps and Gorilla XOR floating-point compression, B47 high-cardinality label indexing pitfalls and budget guardrails, B48 downsampling, retention rollups, and out-of-order ingestion windows for local-first ID host metrics)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID nodes emit local operational telemetry (request latencies, sync queue depths, storage bytes, peer counts) that operators want to retain for weeks without blowing up disk or RAM budgets:

1. How do Gorilla's delta-of-delta timestamp encoding and XOR floating-point compression shrink 16-byte `(i64, f64)` samples down to ~1.3-2 bytes per sample?
2. Why does adding an unbounded label (like `user_id`, `doc_id`, or `request_id`) to a time-series metric cause memory exhaustion via inverted-index explosion?
3. How should local-first ID metrics handle out-of-order samples and retention rollups without running a heavyweight external database?

## 2. Primary Source Findings

### 2.1 Gorilla Delta-of-Delta and XOR Compression (B46)

Facebook's Gorilla / Beringei time-series engine and Prometheus TSDB's chunk format achieve 10x+ compression over raw `(timestamp, float64)` pairs using two simple streaming bit-level tricks (see [Facebook Beringei (Gorilla) Repository](https://github.com/facebookarchive/beringei) and [Prometheus TSDB Chunk Format](https://github.com/prometheus/prometheus/blob/main/tsdb/docs/format/chunks.md)):

- **Delta-of-delta timestamps**: Metrics scraped at regular intervals (e.g., every 15s or 60s) have a nearly constant delta between samples, so `D = (t_n - t_{n-1}) - (t_{n-1} - t_{n-2})` is almost always `0`, encoded in a single `0` bit (with compact variable-bit buckets for jitter).
- **XOR value compression**: Consecutive float64 readings are often identical (`XOR == 0`, 1 bit) or differ only in a narrow band of mantissa bits, allowing the encoder to reuse the previous leading/trailing zero window.

### 2.2 High-Cardinality Label Index Explosion (B47)

Prometheus and VictoriaMetrics maintain an in-memory inverted index mapping `(metric_name, label=value)` pairs to active series IDs (see [Prometheus Storage Documentation](https://prometheus.io/docs/prometheus/latest/storage/), [Prometheus Metric and Label Naming](https://prometheus.io/docs/practices/naming/), and [VictoriaMetrics Key Concepts](https://docs.victoriametrics.com/victoriametrics/keyconcepts/)).

- **Cardinality multiplier**: Every unique combination of label values spawns a distinct time series with its own chunk buffer and index postings. Putting unbounded identifiers (`doc_hash`, `peer_id`, `email`, raw URL path) into metric labels multiplies series counts by orders of magnitude and causes OOM crashes.
- **Separation of concerns**: Keep metrics strictly bounded to low-cardinality dimensions (`route_template`, `status_class`, `storage_op`); route high-cardinality per-request diagnostics to structured traces/logs instead.

### 2.3 Downsampling and Out-of-Order Ingestion (B48)

Local-first nodes and intermittently connected peers frequently deliver delayed or out-of-order telemetry batches:

- **Bounded out-of-order window**: Prometheus TSDB supports a configurable `out_of_order_time_window` holding late samples in a separate head structure before compacting them into immutable 2-hour blocks, preventing late arrivals from rewriting historical chunks indefinitely.
- **Tiered rollups**: Keep raw 15s-60s samples for recent windows (e.g., 24-72 hours) and roll up into 5m/1h `(min, max, sum, count)` summaries for multi-month retention, keeping local disk footprint strictly capped.

## 3. Design Implications for ID

| Telemetry Layer        | Recommended Default for ID                                        | Trade-Off / Guardrail                                                        |
| :--------------------- | :---------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| Metric labels          | Strictly low-cardinality enums (<= 100 values per label)          | Enforce route templates (never raw doc IDs or query strings) in HTTP metrics |
| Local persistence      | Store compact Gorilla/XOR chunks or bounded ring buffers on disk  | Cap total local telemetry disk usage with automatic FIFO block eviction      |
| Long-term history      | Downsample raw metrics to `(min, max, sum, count)` hourly rollups | Avoid storing unbounded high-resolution samples on self-hosted nodes         |
| High-cardinality debug | Emit structured OpenTelemetry spans/logs with sampling            | Never abuse time-series labels as a substitute for event logs                |

## 4. Open Questions and Follow-Up Hooks

- Should ID include a tiny built-in local metrics ring buffer (e.g., 7-day rolling window) so self-hosters get immediate health graphs without deploying Prometheus/Grafana?
- What strict CI lint or runtime check should reject registering any metric label that exceeds a configured cardinality cap?

## 5. Primary Sources

1. [Prometheus Storage Documentation](https://prometheus.io/docs/prometheus/latest/storage/)
2. [Prometheus TSDB Chunk Format Specification](https://github.com/prometheus/prometheus/blob/main/tsdb/docs/format/chunks.md)
3. [VictoriaMetrics Key Concepts](https://docs.victoriametrics.com/victoriametrics/keyconcepts/)
4. [Facebook Beringei (Gorilla) Repository](https://github.com/facebookarchive/beringei)
5. [Prometheus Metric and Label Naming Best Practices](https://prometheus.io/docs/practices/naming/)
   | Telemetry Layer | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Metric labels | Strictly low-cardinality enums (<= 100 values per label) | Enforce route templates (never raw doc IDs or query strings) in HTTP metrics |
   | Local persistence | Store compact Gorilla/XOR chunks or bounded ring buffers on disk | Cap total local telemetry disk usage with automatic FIFO block eviction |
   | Long-term history | Downsample raw metrics to `(min, max, sum, count)` hourly rollups | Avoid storing unbounded high-resolution samples on self-hosted nodes |
   | High-cardinality debug | Emit structured OpenTelemetry spans/logs with sampling | Never abuse time-series labels as a substitute for event logs |
