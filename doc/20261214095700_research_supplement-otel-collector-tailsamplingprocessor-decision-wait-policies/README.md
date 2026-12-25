# Research Supplement: OpenTelemetry Collector `tailsamplingprocessor` -- Policies, Routing & Sizing

- **Batch**: `21513-b152` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G199`-`G201`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Contrib [`tailsamplingprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/tailsamplingprocessor/README.md), covering the single-collector trace-affinity invariant, pipeline ordering relative to context-dependent processors, core sizing parameters, policy evaluators, and decision telemetry.

## 2. Deployment & Pipeline Ordering Invariants (`G199`)

- **Trace-ID affinity**: All spans belonging to a given trace **must** arrive at the same collector instance for tail-based sampling decisions to be accurate. Multi-replica deployments require a trace-ID-routing tier (such as `loadbalancingexporter`) upstream of the tail-sampling collectors.
- **No `groupbytraceprocessor` needed**: `tailsamplingprocessor` aggregates spans by trace ID internally and does not require `groupbytraceprocessor` ahead of it.
- **Context-loss ordering**: Because `tailsamplingprocessor` buffers and reassembles spans into new batches, original incoming request/client context is lost. It **must** be placed _after_ any processor that relies on incoming connection context (such as `k8sattributesprocessor`).

## 3. Buffering Parameters and Policy Evaluators (`G200`)

- **Sizing controls**:
  - `decision_wait`: Time from arrival of a trace's first span until sampling policies are evaluated.
  - `num_traces`: Maximum number of traces held in memory before eviction.
  - `expected_new_traces_per_sec`: Hint used to pre-size internal data structures.
- **Built-in policy types**: `always_sample`, `latency` (earliest start to latest end timestamp), `status_code` (`OK`, `ERROR`, `UNSET`), `string_attribute` (exact or regex), `numeric_attribute`, `boolean_attribute`, `trace_state`, `trace_flags`, `span_count`, `probabilistic` (FNV-1a trace-ID hash with `hash_salt`, or W3C `tracestate` when `processor.tailsamplingprocessor.usetracestate` is enabled), `rate_limiting` (token bucket in spans/sec), and `bytes_limiting` (token bucket in bytes/sec with burst capacity).
- **Composed policies**: `and` requires all subpolicies to match; `composite` evaluates ordered subpolicies with `max_total_spans_per_second` and percentage `rate_allocation` budgets.

## 4. Telemetry, Decision Cache, and Feature Gates (`G201`)

- **Decision attribution**: The processor records `tailsampling.policy`, `tailsampling.composite_policy` (when a composite policy matches), and `tailsampling.cached_decision` (when a late-arriving span is decided via the decision cache).
- **Tail storage extension gate**: Configuring `tail_storage` requires enabling the `processor.tailsamplingprocessor.tailstorageextension` feature gate; setting `tail_storage` while the gate is disabled causes configuration validation to fail at startup.

## 5. Actionable Engineering & Lint Takeaways

1. **Enforce two-tier trace-ID routing before horizontal tail sampling**: Never run multiple replicas of `tailsamplingprocessor` behind a round-robin load balancer.
2. **Place `k8sattributes` and other context-dependent processors before `tail_sampling` in `service.pipelines.traces.processors`**: Prevent silent metadata loss caused by span reassembly.
3. **Pair `tailsamplingprocessor` with `memorylimiterprocessor` and tuned `num_traces`/`decision_wait`**: Bound memory growth under traffic spikes and monitor eviction/cache-decision metrics.

## 6. References

- [OpenTelemetry Collector Contrib: Tail Sampling Processor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/tailsamplingprocessor/README.md)
