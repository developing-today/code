# Track G Supplement (G61-G63): OpenTelemetry Head-Based vs. Tail-Based Sampling in the Collector

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, SRE & Incident Response) -- `G61`, `G62`, `G63`
- **Created**: 2026-12-12T06:12:30Z

## 1. Scope & Motivation

Tracing 100% of production requests drives prohibitive ingest and storage costs at
scale, but naive random sampling drops rare errors and tail-latency outliers that
engineers need during incident triage. OpenTelemetry separates sampling into
**head-based** decisions at trace creation and **tail-based** decisions after
spans are assembled in the OpenTelemetry Collector.

## 2. Head-Based vs. Tail-Based Sampling Comparison (`G61`)

| Dimension                        | Head Sampling (`ParentBased` + `TraceIdRatioBased`)                    | Tail Sampling (`tail_sampling` Processor)                                    |
| -------------------------------- | ---------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| **Decision point**               | At root span creation; propagated via W3C `traceparent` / `tracestate` | Downstream in Collector after waiting `decision_wait` for spans to arrive    |
| **Error & latency awareness**    | Cannot guarantee keeping traces that fail or become slow later         | Can sample 100% of error traces, high-latency traces, or specific attributes |
| **Infrastructure cost**          | Minimal memory; stateless across collectors                            | High Collector RAM (`num_traces`) and trace-ID-consistent routing required   |
| **Failure / fragmentation risk** | None for in-flight spans once root decides                             | Spans arriving after `decision_wait` cause fragmented traces                 |

Primary references:

- OpenTelemetry Concepts -- Sampling: https://opentelemetry.io/docs/concepts/sampling/
- OpenTelemetry Blog -- Tail Sampling in the Collector: https://opentelemetry.io/blog/2022/tail-sampling/
- OpenTelemetry Spec -- TraceState Probability Sampling: https://opentelemetry.io/docs/specs/otel/trace/tracestate-probability-sampling/

## 3. Collector `tail_sampling` Sizing & Routing Constraints (`G62`)

In the OpenTelemetry Collector `tail_sampling` processor:

- **`decision_wait`** (default `30s`): How long after the first span arrives
  before evaluating policies. Too short fragments long async workflows; too long
  multiplies Collector memory footprint.
- **`num_traces`** (default `50,000`) and **`expected_new_traces_per_sec`**:
  Bound in-memory trace state; exceeding `num_traces` evicts active traces early.
- **Trace-ID Affinity**: All spans for a given `trace_id` MUST land on the same
  tail-sampling Collector instance (typically via a two-tier deployment with a
  trace-ID load-balancing exporter in front of the tail-sampling tier).
- **Cost-Spike Hazard**: Latency- or error-based policies naturally export far
  more traces during an outage; pair them with rate-limiting policies or caps.

## 4. Telemetry Sampling Guidelines for ID (`G63`)

1. **Start with `ParentBased(TraceIdRatioBased)` at the SDK**: Guarantees complete
   traces across microservices with zero stateful collector overhead for baseline
   production traffic.
2. **Add Tiered Tail Sampling Only with Trace-ID Routing**: When adopting
   `tail_sampling` to capture 100% of `ERROR` and `>p99` traces alongside a small
   probabilistic baseline, deploy a trace-ID load-balancing layer ahead of the
   tail-sampling collectors and size RAM for `peak_traces_per_sec * decision_wait`.
3. **Never Derive Exact SLO Metrics from Sampled Traces**: Compute RED/SLO
   counters from unsampled metrics pipelines so sampling bias never skews alerts.
   | Dimension | Head Sampling (`ParentBased` + `TraceIdRatioBased`) | Tail Sampling (`tail_sampling` Processor) |
   | --- | --- | --- |
   | **Decision point** | At root span creation; propagated via W3C `traceparent` / `tracestate` | Downstream in Collector after waiting `decision_wait` for spans to arrive |
   | **Error & latency awareness** | Cannot guarantee keeping traces that fail or become slow later | Can sample 100% of error traces, high-latency traces, or specific attributes |
   | **Infrastructure cost** | Minimal memory; stateless across collectors | High Collector RAM (`num_traces`) and trace-ID-consistent routing required |
   | **Failure / fragmentation risk** | None for in-flight spans once root decides | Spans arriving after `decision_wait` cause fragmented traces |
