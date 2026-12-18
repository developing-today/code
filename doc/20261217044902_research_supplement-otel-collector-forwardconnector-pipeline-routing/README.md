# OpenTelemetry Collector forwardconnector (Same-Signal Pipeline Routing)

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track G (`G373`-`G375`), Batch `21513-b283`
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector/blob/main/connector/forwardconnector/README.md
- **Secondary Source**: https://github.com/open-telemetry/opentelemetry-collector/blob/main/cmd/builder/README.md

## 1. Component Identity & Role

`forwardconnector` (`connector/forwardconnector`, Go module `go.opentelemetry.io/collector/connector/forwardconnector`) is a core OpenTelemetry Collector connector shipped in the `core`, `contrib`, and `k8s` distributions. Unlike signal-converting connectors (such as `spanmetrics` or `count`), `forwardconnector` passes telemetry unchanged between pipelines of the **same signal type**, allowing operators to **merge (fan-in)** or **fork (fan-out)** pipelines without duplicating receiver ingestion or upstream processing stages.

## 2. Signal Support & Zero-Config Surface

| Property               | Specification                                                                                             |
| ---------------------- | --------------------------------------------------------------------------------------------------------- |
| Distributions          | `core`, `contrib`, `k8s`                                                                                  |
| Signal pairs           | Same-signal forwarding (`traces -> traces`, `metrics -> metrics`, `logs -> logs`, `profiles -> profiles`) |
| Stability              | `beta` for traces, metrics, and logs; `alpha` for profiles                                                |
| Configuration settings | None (`connectors: { forward: {} }`)                                                                      |

`forwardconnector` intentionally exposes **no configuration parameters**. Its factory (`NewFactory()`) registers an empty `Config` struct, and all routing topology is expressed declaratively in `service.pipelines` by listing `forward` (or named instances such as `forward/debug`) as an exporter of one or more upstream pipelines and as a receiver of one or more downstream pipelines.

## 3. Canonical Pipeline Topologies

### 3.1 Forking a Pipeline for Temporary Debugging

A common operational pattern documented in the upstream README is attaching a temporary `debug` exporter downstream of a shared `filter` processor without re-running the receiver or filter:

```yaml
receivers:
  foo:
processors:
  filter:
exporters:
  bar:
  debug:
connectors:
  forward:
service:
  pipelines:
    traces:
      receivers: [foo]
      processors: [filter]
      exporters: [bar, forward]
    traces/log:
      receivers: [forward]
      exporters: [debug]
```

### 3.2 Fan-In (Merging) Multiple Upstream Pipelines

Multiple ingress pipelines (for example, distinct receivers with receiver-specific enrichment processors) can each list `forward` in their `exporters` list, converging into a single downstream pipeline (`receivers: [forward]`) that applies shared batching, redaction, or tail processing before export.

## 4. Operational & Spec-Gen Takeaways

- **Single-pass upstream processing**: Forking after a shared processor avoids repeating expensive filtering or attribute mutation across parallel export paths.
- **No implicit mutation or buffering**: Because `forwardconnector` has zero configuration settings and performs direct signal pass-through, backpressure and mutability semantics follow standard Collector pipeline fanout rules; downstream pipelines that mutate shared telemetry must rely on Collector fanout cloning or dedicated processors.
- **Custom builder inclusion**: When assembling minimal distributions with `ocb`, `forwardconnector` is referenced directly from the core `go.opentelemetry.io/collector/connector/forwardconnector` module without requiring `opentelemetry-collector-contrib`.
