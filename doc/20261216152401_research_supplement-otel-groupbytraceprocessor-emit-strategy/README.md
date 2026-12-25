# OpenTelemetry Collector `groupbytraceprocessor`: Buffering, `emit_strategy`, and Telemetry Metrics

- **Batch**: `21513-b256` (`Track G`, cells `G337`-`G339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose and Pipeline Placement

The `groupbytraceprocessor` in `opentelemetry-collector-contrib` (`processor/groupbytraceprocessor`) buffers incoming spans in memory keyed by trace ID and waits a configurable duration before releasing assembled traces downstream. Downstream components that require complete trace context -- such as `spanmetricsconnector` with `self_time: true` or trace-level samplers -- rely on `groupbytraceprocessor` (or an equivalent trace-assembly stage) ahead of them in the traces pipeline.

## 2. Core Configuration Parameters

| Parameter       | Default               | Behavior                                                                                                                                                                                                                              |
| --------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `wait_duration` | -- (e.g., `5s`-`10s`) | Time window the processor waits for spans belonging to a trace (or service subtrace) to arrive before releasing the batch downstream.                                                                                                 |
| `num_traces`    | `1,000,000`           | Maximum number of traces held concurrently in internal storage. Higher values increase memory footprint; too low a value triggers premature eviction.                                                                                 |
| `num_workers`   | `1`                   | Number of concurrent worker goroutines processing trace events (`GOMAXPROCS` is a standard starting point for tuning).                                                                                                                |
| `emit_strategy` | `"trace"`             | Controls span-emission granularity: `"trace"` buffers all spans for a trace and emits them together after `wait_duration`; `"service"` buffers spans per service visit and releases one batch per service call after `wait_duration`. |

### Multi-Visit Behavior Under `emit_strategy: service`

When a distributed trace visits the same service more than once (for example, `A -> B -> C -> B`), `emit_strategy: service` treats each visit to `B` as a distinct call and releases it as its own batch. Each call waits out `wait_duration` starting from its own first span, preventing downstream consumers from conflating separate invocations of the same service.

### Configuration Example

```yaml
processors:
  groupbytrace/full:
    wait_duration: 10s
    num_traces: 1000
    num_workers: 2
  groupbytrace/service:
    wait_duration: 5s
    num_traces: 100000
    emit_strategy: service
```

## 3. Built-In Observability Metrics

| Metric                                                                                             | Operational Signal                                                                                                                                                                                      |
| -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `otelcol_processor_groupbytrace_conf_num_traces`                                                   | Static configured `num_traces` capacity ceiling.                                                                                                                                                        |
| `otelcol_processor_groupbytrace_num_traces_in_memory`                                              | Current buffered traces awaiting `wait_duration` expiry; scales with traffic rate and `wait_duration`.                                                                                                  |
| `otelcol_processor_groupbytrace_traces_evicted`                                                    | Traces evicted early due to capacity pressure. Should stay at or near zero; sustained non-zero values indicate `num_traces` is undersized or `wait_duration` is too long.                               |
| `otelcol_processor_groupbytrace_num_events_in_queue`                                               | Internal event queue depth; ideally near zero outside brief storage spikes.                                                                                                                             |
| `otelcol_processor_groupbytrace_spans_released` / `otelcol_processor_groupbytrace_traces_released` | Counts of spans and traces released to the next pipeline stage.                                                                                                                                         |
| `otelcol_processor_groupbytrace_event_latency_bucket`                                              | Event handling latency tagged with `onTraceReceived`, `onTraceExpired`, `onTraceReleased`, `onTraceRemoved`, and (for `emit_strategy: service`) `subtrace_tick` recorded once per worker timer wake-up. |

## 4. Primary References

- OpenTelemetry Collector Contrib -- `groupbytraceprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/groupbytraceprocessor/README.md
- OpenTelemetry Collector Contrib -- `spanmetricsconnector` README (noting `groupbytrace` prerequisite for `self_time`): https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/spanmetricsconnector/README.md
