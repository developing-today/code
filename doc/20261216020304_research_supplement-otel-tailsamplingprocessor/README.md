# Research Supplement: OpenTelemetry Collector `tailsamplingprocessor`

- **Batch**: `21513-b233` | **Track**: `G` (`G307`-`G309`)
- **Primary Sources**:
  - [opentelemetry-collector-contrib: tailsamplingprocessor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/tailsamplingprocessor/README.md)
  - [OpenTelemetry Demo: Tail-Based Sampling with service.criticality](https://opentelemetry.io/docs/demo/sample-configurations/tail-sampling-service-criticality/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. G307 -- Trace Buffering, Routing, and Pipeline Placement

The OpenTelemetry Collector `tailsamplingprocessor` (`tail_sampling`) buffers spans in memory for a configurable window before deciding whether to keep or discard an entire distributed trace based on full-trace outcomes (errors, high latency, or attributes).

- **Trace-Affinity Routing Requirement**: **All spans belonging to the same `trace_id` MUST arrive at the same Collector instance** for accurate tail sampling. Multi-replica deployments require a two-tier architecture where an upstream gateway tier uses `loadbalancingexporter` (routing by `traceID`) into a downstream tail-sampling Collector tier.
- **Built-In Trace Grouping**: Spans are grouped internally by `trace_id`, so `groupbytraceprocessor` is NOT needed upstream.
- **Pipeline Ordering Constraint**: `tail_sampling` reassembles spans into new batches, stripping original incoming request context; it MUST be placed **after** context-dependent processors such as `k8sattributes`.
- **Core Sizing Parameters**:
  - `decision_wait` (e.g., `10s`): Duration to wait after the first span of a trace arrives before evaluating policies.
  - `num_traces` (e.g., `100000`): Maximum number of traces held in the in-memory circular buffer.
  - `expected_new_traces_per_sec`: Pre-allocation hint for internal trace maps.

## 2. G308 -- Policy Evaluation Precedence and Composability

Policies are evaluated across all buffered spans of a trace once `decision_wait` elapses:

- **Decision Precedence**:
  1. Any explicit `drop` policy match -> trace is **NOT sampled** (hard drop).
  2. Any positive `sample` match (e.g., `status_code`, `latency`, `string_attribute`, `probabilistic`, `rate_limiting`, `always_sample`, `and`, `composite`, or `ottl_condition`) -> trace **IS sampled** (OR semantics across top-level policies).
  3. Otherwise -> trace is **NOT sampled**.
  - Note: Legacy `InvertSampled` / `InvertNotSampled` decisions from `invert_match` are deprecated (controlled by feature gate `processor.tailsamplingprocessor.disableinvertdecisions`).
- **Policy Attribution**: Enabling feature gate `processor.tailsamplingprocessor.recordpolicy` annotates sampled spans with `tailsampling.policy` (and `tailsampling.composite_policy` where applicable) so operators can audit which rule retained each trace.

## 3. G309 -- Eviction Risks, Telemetry, and Spec-Gen Invariants

- **Circular Buffer Eviction (`num_traces` vs. `decision_wait`)**: When active traces exceed `num_traces`, the oldest trace is evicted before `decision_wait` expires and silently dropped without sampling. Monitor `otelcol_processor_tail_sampling_sampling_trace_removal_age` (comparing low percentiles such as `p1` against `decision_wait`) and `otelcol_processor_tail_sampling_sampling_decision_timer_latency` (keeping downstream export latency under `1s` via asynchronous batching/queuing so timer ticks do not back up).
- **Spec-Gen Invariants**: Any OpenTelemetry Collector pipeline generator configuring `tail_sampling` MUST enforce: (1) `tail_sampling` ordered strictly after `k8sattributes` and other context-reading processors, (2) trace-ID-consistent load balancing whenever collector replicas `> 1`, (3) `num_traces >= peak_traces_per_sec * decision_wait_seconds` with headroom to prevent premature circular-buffer eviction, and (4) explicit `memory_limiter` protection upstream.
