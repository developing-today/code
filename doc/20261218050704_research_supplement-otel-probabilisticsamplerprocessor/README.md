# OpenTelemetry Collector `probabilisticsamplerprocessor`

Refs #21513, #18437, #20785

## Primary Sources

- [opentelemetry-collector-contrib `probabilisticsamplerprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/probabilisticsamplerprocessor/README.md)
- [opentelemetry-collector-contrib `pkg/sampling` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/pkg/sampling/README.md)

## Purpose & Stateless Design

`probabilisticsamplerprocessor` samples trace spans and log records statelessly on a per-item basis without buffering entire traces in memory (unlike `tailsamplingprocessor`, which requires trace affinity and memory buffering).

- **Traces**: Computes deterministic sampling decisions from the `TraceID` using the configured `sampling_percentage` (defaults to `0`; values `>= 100` sample all items).
- **Logs**: Determines the randomness source via `attribute_source` (`traceID` or `record`) and `from_attribute` (used when `attribute_source: record` or when `TraceID` is absent).
- **`sampling.priority` override**: Recognizes the OpenTracing `sampling.priority` attribute (or a custom log attribute configured via `sampling_priority`), which takes precedence over hashing and can force `0%` or `100%` sampling.

## Consistency Guarantee & Sub-Trace Completeness

- **Consistency property**: For any span in a trace, if a sampler configured with a lower probability selects it, any consistent sampler with a higher probability MUST also select it.
- **Multi-tier sub-trace completeness**: In a multi-tier deployment (for example, `1%` at tier 1, `10%` at tier 2, `50%` at tier 3), consistent probability sampling ensures `1%` of traces are complete end-to-end, `10%` are sub-trace complete from tier 2 downward, and `50%` are sub-trace complete at tier 3 -- provided downstream probabilities are greater than or equal to upstream probabilities.
- **W3C `TraceState` fields**: OpenTelemetry consistent probability sampling uses the `ot` section of W3C `TraceState` (`th` for threshold and `rv` for explicit randomness overriding `TraceID` randomness) and supports `mode: "proportional"`.

## Multi-Layer Collector `hash_seed` Pitfall

- When chaining multiple Collector layers in series to compose sampling rates (e.g., `10%` at layer 1 followed by `10%` at layer 2 to yield `1%` overall), each layer MUST configure a distinct `hash_seed`. Reusing the same `hash_seed` across layers causes every item passing layer 1 to hash identically and pass layer 2 as well, defeating the second stage's sampling rate.
