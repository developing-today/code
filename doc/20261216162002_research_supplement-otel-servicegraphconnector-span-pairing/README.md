# OpenTelemetry Collector `servicegraphconnector`: Span Pairing, Store TTL, and Virtual Nodes

- **Batch**: `21513-b258` (`Track G`, cells `G340`-`G342`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose and Edge Detection Model

The `servicegraphconnector` in `opentelemetry-collector-contrib` (`connector/servicegraphconnector`) consumes trace spans and emits metrics describing directed edges between services (for example, `traces_service_graph_request_total{client="app", server="db", connection_type="database"}`), powering service-topology maps, error-rate overlays, and latency histograms in backends such as Grafana.

### Supported Edge Patterns

1. **Direct RPC / HTTP Calls (`connection_type`: unset)**: Pairs a parent `span.kind = client` span with a child `span.kind = server` span.
2. **Messaging Systems (`connection_type: messaging_system`)**: Pairs a `span.kind = producer` span with a `span.kind = consumer` span.
3. **Database Calls (`connection_type: database`)**: Synthesizes an edge from a `span.kind = client` span carrying database semantic attributes (configured via `database_name_attributes`, defaulting to `[db.name, db.namespace]`).

Duration histograms are recorded from both client and server perspectives, and custom `dimensions` are prefixed to distinguish client-side vs. server-side span origin.

## 2. Key Configuration Parameters

| Parameter                              | Default                                                                               | Role                                                                                                                                               |
| -------------------------------------- | ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `latency_histogram_buckets`            | `[2ms, 4ms, ..., 15s]`                                                                | Explicit histogram bucket boundaries (mutually exclusive with `exponential_histogram_max_size`).                                                   |
| `exponential_histogram_max_size`       | unset                                                                                 | Switches latency output to OpenTelemetry exponential histograms with the given bucket cap.                                                         |
| `store.ttl` / `store.max_items`        | `2s` / `1000`                                                                         | In-memory span-pairing store TTL and item cap; increase for long-lived RPCs or high-throughput gateways.                                           |
| `store_expiration_loop` / `cache_loop` | `2s` / `1m`                                                                           | Background intervals for expiring unpaired spans and cleaning the internal cache.                                                                  |
| `virtual_node_peer_attributes`         | `[peer.service.name, peer.service, db.name, db.namespace, db.system, db.system.name]` | Priority-ordered client-span attributes used to synthesize a virtual server node when the downstream peer is uninstrumented (set `[]` to disable). |
| `virtual_node_extra_label`             | `false`                                                                               | When `true`, adds `virtual_node="client"` or `virtual_node="server"` to mark uninstrumented endpoints.                                             |
| `metrics_flush_interval`               | `60s`                                                                                 | Cadence for flushing aggregated edge metrics downstream.                                                                                           |
| `metrics_timestamp_offset`             | `0`                                                                                   | Optional offset subtracted from emitted metric timestamps to align with delayed span arrival.                                                      |

## 3. Distributed Deployment Constraint

Because `servicegraphconnector` pairs parent and child spans in an **in-memory store**, spreading spans of the same trace across multiple Collector replicas breaks reliable edge pairing. In horizontally scaled Collector tiers, place a trace-ID-aware load-balancing exporter (`loadbalancingexporter`) upstream so all spans sharing a `trace_id` land on the same `servicegraphconnector` instance.

## 4. Primary References

- OpenTelemetry Collector Contrib -- `servicegraphconnector` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/servicegraphconnector/README.md
