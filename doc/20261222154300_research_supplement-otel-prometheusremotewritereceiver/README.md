# Research Supplement: OpenTelemetry Collector `prometheusremotewritereceiver`

- **Batch**: `21513-b542` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G718-G720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `receiver/prometheusremotewritereceiver/README.md`: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/prometheusremotewritereceiver/README.md>
  - Go Package Documentation (`prometheusremotewritereceiver`): <https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/prometheusremotewritereceiver>
  - Prometheus Remote Write 2.0 Specification: <https://prometheus.io/docs/specs/prw/remote_write_spec_2_0/>

## 1. Purpose and Protocol Scope

The `prometheusremotewritereceiver` (`prometheus_remote_write` in Collector YAML) ingests Prometheus metrics pushed over HTTP and translates them into OpenTelemetry Protocol (OTLP) metrics. Unlike legacy Remote Write 1.0 endpoints, this component focuses exclusively on the **Prometheus Remote Write 2.0 protocol**, requiring Prometheus senders to declare `protobuf_message: io.prometheus.write.v2.Request` in their `remote_write` configuration.

## 2. Configuration and Compression Semantics

The receiver builds on `confighttp` server settings. A minimal configuration exposes an HTTP endpoint and optionally tunes the Resource Metrics Cache:

```yaml
receivers:
  prometheus_remote_write:
    endpoint: 0.0.0.0:9090
    resource_cache_size: 5000
```

Key operational details:

1. **Snappy Block Compression**: Per Prometheus Remote Write 2.0, `compression_algorithms` defaults to `["snappy"]`, where the `snappy` decoder accepts **Snappy block format** only; framed streams require `x-snappy-framed`.
2. **Resource Metrics Cache (`resource_cache_size`)**: Defaults to `1000` and must be greater than `0`. It bounds the number of `job`/`instance` pairs whose `target_info` resource attributes are retained across requests. Sizing it below the cardinality of active `job`/`instance` pairs causes `target_info` attributes to be dropped between requests.
3. **Eviction Observability**: Every cache eviction increments the internal counter `otelcol_receiver_prometheusremotewrite_resource_cache_evictions`. Sustained growth signals that `resource_cache_size` should be raised.

## 3. Prometheus Sender Prerequisites

Translating Remote Write 2.0 payloads accurately into OTLP requires metric metadata (metric `Type`, `Unit`, and `Help` description). Because Prometheus does not append metadata records to its Write-Ahead Log (WAL) by default, Prometheus instances sending to this receiver must enable the WAL metadata feature flag:

```sh
./prometheus --config.file config.yml --enable-feature=metadata-wal-records
```

And configure the sender block:

```yaml
remote_write:
  - url: "<prometheus_remote_write_receiver_endpoint>"
    protobuf_message: io.prometheus.write.v2.Request
```

## 4. Compatibility and Design Notes

Because the Prometheus Remote Write 2.0 specification evolved across releases, Collector Contrib versions pin compatibility windows against Prometheus versions (for example, `v0.141.0` and earlier targeting Prometheus `3.7.x` and earlier). When operating mixed-version fleets, align Collector Contrib upgrades with Prometheus Remote Write 2.0 wire-format revisions and monitor `otelcol_receiver_prometheusremotewrite_resource_cache_evictions` alongside HTTP status metrics.
