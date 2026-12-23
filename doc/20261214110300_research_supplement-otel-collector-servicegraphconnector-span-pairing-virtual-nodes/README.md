# Research Supplement: OpenTelemetry Collector `servicegraphconnector` -- Span Pairing, Virtual Nodes & Sizing

- **Batch**: `21513-b155` (`code-producer-seat`)
- **Track / Cells**: Track G (`G202`-`G204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Contrib [`servicegraphconnector` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/servicegraphconnector/README.md), covering how trace spans are paired into service-topology metrics, multi-instance trace-affinity routing, in-memory store sizing, virtual nodes for uninstrumented peers, and histogram configuration.

## 2. Span Pairing Rules and Trace-Affinity Invariant (`G202`)

`servicegraphconnector` consumes traces as an exporter and emits metrics as a receiver describing edges (`client`, `server`, `connection_type`) between services:

- **Direct RPC/HTTP calls**: Pairs an outgoing `span.kind = client` span with its child `span.kind = server` span (`connection_type = unset`).
- **Messaging edges**: Pairs a `span.kind = producer` span with its child `span.kind = consumer` span (`connection_type = messaging_system`).
- **Database edges**: Inspects `span.kind = client` spans carrying database attributes (`database_name_attributes`, default `[db.name, db.namespace]`) and emits `connection_type = database`.
- **Single-instance pairing invariant**: If spans of the same trace are split across multiple collector replicas, parent-child spans cannot be paired reliably. Horizontal deployments must place a trace-ID-aware load-balancing exporter tier ahead of collectors running `servicegraphconnector`.

## 3. In-Memory Store, Flush Cadence & Histogram Modes (`G203`)

- **In-memory pairing store (`store`)**: Buffers unpaired spans with `ttl` (default `2s`) and `max_items` (default `1000`), swept by `store_expiration_loop` (default `2s`) and `cache_loop` (default `1m`). Under high fan-out or slow RPCs, an undersized `store.ttl` or `store.max_items` causes dropped edges.
- **Histogram choice**: Configure **either** explicit `latency_histogram_buckets` (default `[2ms .. 15s]`) **or** `exponential_histogram_max_size`, not both.
- **Flush and timestamp offset**: `metrics_flush_interval` (default `60s`) controls emission cadence; `metrics_timestamp_offset` (default `0`) optionally shifts emitted metric timestamps backward by a fixed duration.

## 4. Virtual Nodes and Dimension Cardinality (`G204`)

- **Virtual server nodes**: `virtual_node_peer_attributes` (default `[peer.service.name, peer.service, db.name, db.namespace, db.system, db.system.name]`, evaluated in priority order) synthesizes virtual server nodes for uninstrumented downstream dependencies (an empty list disables virtual nodes). `virtual_node_extra_label` (default `false`) attaches `virtual_node=client|server`.
- **Custom dimensions**: Adding labels via `dimensions` prefixes them by origin (`client` or `server` span kind). High-cardinality span attributes in `dimensions` multiply time-series volume across every service edge.

## 5. Actionable Engineering & Lint Takeaways

1. **Always route traces by trace ID ahead of `servicegraphconnector` replicas**: Round-robin load balancing silently drops service-graph edges.
2. **Tune `store.ttl` and `store.max_items` above expected p99 span-arrival skew**: Monitor the dropped-spans metric to detect pairing-store eviction.
3. **Allowlist only low-cardinality attributes in `dimensions` and configure either explicit buckets or exponential histograms**: Prevent Prometheus/OTLP metric cardinality blowups and invalid config combinations.

## 6. References

- [OpenTelemetry Collector Contrib: Service Graph Connector README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/servicegraphconnector/README.md)
