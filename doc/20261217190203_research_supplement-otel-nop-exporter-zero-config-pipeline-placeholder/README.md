# OpenTelemetry Collector nopexporter: Zero-Config Pipeline Placeholder and Throughput Testing

- **Batch**: `21513-b312` (`Track G`, cells `G412`-`G414`)
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector/blob/main/exporter/nopexporter/README.md
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Purpose and Stability Matrix

The OpenTelemetry Collector No-op exporter (`nopexporter`, component type `nop`) acts as a zero-overhead sink/placeholder exporter that accepts and discards incoming telemetry without performing I/O or returning errors.

- **Stability**: `beta` for `traces`, `metrics`, and `logs`; `alpha` for `profiles`.
- **Distributions**: Included by default in the `core`, `contrib`, and `k8s` Collector distributions.

## 2. Configuration Semantics

`nopexporter` takes **no configuration parameters**. Declaring it in the Collector configuration requires only an entry under `exporters:`:

```yaml
exporters:
  nop: {}
```

Explicitly writing `{}` (an empty mapping rather than an omitted/null value) is recommended so YAML re-serialization tools (such as the OpenTelemetry Operator) preserve the component definition cleanly without turning it into `null`.

## 3. Primary Operational Use Cases

1. **Extension-Only Collector Instances**: Satisfies the Collector pipeline schema requirement when running an instance primarily for extensions (such as health checks, zPages, or storage extensions) without shipping telemetry to an external backend.
2. **Receiver and Processor Benchmarking**: Isolates receiver ingestion and processor CPU/memory throughput from downstream network latency, serialization overhead, or backend backpressure during load testing.
3. **Dry-Run Pipeline Validation**: Enables validating complex routing connectors or transformation processors in staging before attaching production OTLP endpoints.

## 4. Operational Invariants for Spec-Gen Tooling

- Always serialize `nop: {}` explicitly when generating Collector YAML configs to maintain compatibility with Operator CRD reconciliation.
- Never deploy `nop` as the sole exporter on production telemetry pipelines where silent data drop would mask missing observability coverage; flag `nop` in production config linters.
