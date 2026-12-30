# OpenTelemetry Collector `groupbytraceprocessor`

- **Track / Cells**: Track G (`G259`, `G260`, `G261`)
- **Batch**: `21513-b197` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Stateful Trace Buffering and Configuration

The Group by Trace Processor (`groupbytraceprocessor` in `opentelemetry-collector-contrib`) collects spans sharing the same trace ID into memory for a fixed window before releasing the assembled batch to downstream processors (such as tail-sampling or trace-aware filters):

- **`wait_duration`**: How long to buffer spans before releasing a trace. Late spans arriving after release start a fresh `wait_duration` window and are emitted as a separate batch.
- **`num_traces`** (default: **`1,000,000`**): Maximum number of concurrent traces retained in internal storage; exceeding capacity evicts buffered traces early.
- **`num_workers`** (default: **`1`**): Number of concurrent workers processing the internal event queue (often tuned starting around `GOMAXPROCS`).
- **`emit_strategy`** (default: `"trace"`):
  - **`"trace"`**: Buffers all spans for a trace ID and releases them together after `wait_duration`.
  - **`"service"`**: Buffers spans per distinct call through a service (e.g., `A -> B -> C -> B` emits two separate batches for the two visits to `B`, each waiting `wait_duration` from its own first span).

## 2. Operational Telemetry and Sizing Signals

Key internal metrics exposed by `groupbytraceprocessor`:

- **`otelcol_processor_groupbytrace_traces_evicted`**: Must remain `0` (or near zero); sustained evictions indicate `num_traces` is too small or `wait_duration` is too long for arrival concurrency.
- **`otelcol_processor_groupbytrace_num_traces_in_memory`** and **`otelcol_processor_groupbytrace_conf_num_traces`**: Track active buffer occupancy against configured capacity.
- **`otelcol_processor_groupbytrace_num_events_in_queue`**: Should stay near zero; sustained spikes signal worker or storage bottlenecks.
- **`otelcol_processor_groupbytrace_spans_released` / `traces_released`** and **`event_latency_bucket`** (`onTraceReceived`, `onTraceExpired`, `onTraceReleased`, `onTraceRemoved`, and `subtrace_tick` under `emit_strategy: service`).

## 3. Primary Sources

- OpenTelemetry Collector Contrib `groupbytraceprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/groupbytraceprocessor/README.md
