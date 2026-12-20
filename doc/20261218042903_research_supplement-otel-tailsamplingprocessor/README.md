# OpenTelemetry Collector `tailsamplingprocessor`

Refs #21513, #18437, #20785

## Primary Source

- [opentelemetry-collector-contrib `tailsamplingprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/tailsamplingprocessor/README.md)

## Architecture & Pipeline Placement

`tailsamplingprocessor` buffers spans in memory and evaluates sampling policies once a trace has had time to complete (`decision_wait`).

- **Trace affinity requirement**: All spans belonging to a given trace MUST arrive at the same Collector instance (typically via a load-balancing exporter upstream) for accurate tail-based decisions. It can be used directly without `groupbytraceprocessor`.
- **Pipeline ordering**: Must be placed **after** any processor that relies on incoming connection context (such as `k8sattributesprocessor`), because `tailsamplingprocessor` reassembles spans into new batches and discards original connection context.

## Core Sampling Policies & Decision Flow

Supported policy types include:

- `always_sample`: samples every trace.
- `latency`: samples traces whose span duration (earliest start time to latest end time) exceeds `threshold_ms` (optionally bounded).
- `status_code`: matches `OK`, `ERROR`, or `UNSET`.
- `string_attribute` / `numeric_attribute`: matches resource or record attributes via exact/regex string checks or numeric `min_value`/`max_value` bounds.
- `probabilistic`: hashes trace IDs with FNV-1a and `hash_salt` by default, or reads/writes OpenTelemetry `rv`/`th` fields in W3C `tracestate` when `processor.tailsamplingprocessor.usetracestate` is enabled.

**Decision precedence**: Any explicit `drop` (or deprecated `inverted not sample`) decision drops the trace; otherwise a `sample` decision keeps the trace.

## Buffer Sizing, Decision Cache & Feature Gates

- **Premature eviction monitoring**: Traces evicted from the circular buffer before `decision_wait` expires are dropped without sampling; monitor `otelcol_processor_tail_sampling_sampling_trace_removal_age` (for example comparing p1 age against `decision_wait`) to size memory and `num_traces`.
- **Decision cache**: Remembers sampled trace IDs after span data is released so late-arriving spans for an already-sampled trace still receive the same keep decision until evicted from the cache.
- **Key feature gates**:
  - `processor.tailsamplingprocessor.recordpolicy`: stamps `tailsampling.policy` (and `tailsampling.composite_policy`) on sampled spans to attribute which policy matched.
  - `processor.tailsamplingprocessor.usetracestate`: enables W3C `tracestate` probability sampling propagation.
  - `processor.tailsamplingprocessor.disableinvertdecisions`: maps `invert_match` to standard `Sampled`/`NotSampled` decisions ahead of deprecated invert-decision removal.
