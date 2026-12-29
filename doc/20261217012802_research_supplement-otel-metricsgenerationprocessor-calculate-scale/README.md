# Research Supplement: OpenTelemetry Collector `metricsgenerationprocessor`

- **Batch**: `21513-b276`
- **Track / Cells**: Track G (`G364`-`G366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Rule Types

The OpenTelemetry Collector Contrib `metricsgenerationprocessor` (configured as `metricsgeneration`) derives new metrics in-pipeline from incoming Gauge or Sum metrics according to a list of declarative rules.

| Rule `type` | Operands                                            | Supported `operation` Values                       | Typical Use Case                                                                                                      |
| ----------- | --------------------------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `calculate` | `metric1` and `metric2` (both must be Gauge or Sum) | `add`, `subtract`, `multiply`, `divide`, `percent` | Derive utilization ratios (for example, `pod.cpu.utilized = pod.cpu.usage / node.cpu.limit`).                         |
| `scale`     | `metric1` + constant `scale_by`                     | `add`, `subtract`, `multiply`, `divide`, `percent` | Unit conversion (for example, `pod.memory.usage.megabytes * 1048576` -> `pod.memory.usage.bytes` with `unit: Bytes`). |

## 2. Behavioral Details and Feature Gate

- **Output Metric Type**: A `calculate` rule emits a new metric with the **same metric type** (Gauge or Sum) as `metric1`.
- **Empty Metric Suppression**: If no valid data points can be computed for a rule (for example, missing operand or division-by-zero), the processor skips emitting the new metric rather than outputting an empty series.
- **Attribute Matching (`metricsgeneration.MatchAttributes`)**:
  - **Default (feature gate disabled)**: `calculate` uses the **first data point's value** from `metric2` across computations.
  - **Feature gate enabled**: `calculate` pairs data points from `metric1` and `metric2` whose overlapping attributes match. Pipelines with multi-series metrics should explicitly enable `metricsgeneration.MatchAttributes` to avoid silently applying a single `metric2` point to unrelated series.

## 3. Configuration Structure

```yaml
processors:
  metricsgeneration:
    rules:
      - name: pod.cpu.utilized
        type: calculate
        metric1: pod.cpu.usage
        metric2: node.cpu.limit
        operation: divide
      - name: pod.memory.usage.bytes
        unit: Bytes
        type: scale
        metric1: pod.memory.usage.megabytes
        operation: multiply
        scale_by: 1048576
```

## 4. Primary Sources

- [Go Package Reference: metricsgenerationprocessor](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/metricsgenerationprocessor)
- [OpenTelemetry Collector Contrib: metricsgenerationprocessor/doc.go](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/metricsgenerationprocessor/doc.go)

## Follow-up

- [AUDIT.md](AUDIT.md) — MatchAttributes gate audit (#27083).
