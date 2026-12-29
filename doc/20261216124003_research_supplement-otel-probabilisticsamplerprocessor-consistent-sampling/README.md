# OpenTelemetry Collector `probabilisticsamplerprocessor`

- **Batch**: `21513-b251` (`Track G`, cells `G331`-`G333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `probabilisticsamplerprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/probabilisticsamplerprocessor/README.md
  - Diagnosing `missing_randomness` in `equalizing` / `proportional` Log Sampling Modes: https://oneuptime.com/blog/post/2026-12-03-diagnose-missing-randomness-opentelemetry-log-sampler/view

## 1. Stateless Head/Collector Sampling vs. Tail Sampling

Unlike `tailsamplingprocessor` (which buffers entire traces in memory until `decision_wait`), `probabilisticsamplerprocessor` evaluates each span or log record **statelessly** on a per-item basis. It supports both **traces** and **logs** pipelines, as well as a `sampling.priority` annotation that forces `0%` or `100%` sampling when present.

## 2. Consistent Probability Sampling & Sub-Trace Completeness

A key property of `probabilisticsamplerprocessor` is **consistent probability sampling**:

- **Monotonicity (Consistency guarantee)**: For any trace or group sharing a deterministic randomness source, if a sampler configured at a lower probability (for example, `1%`) selects an item, then any consistent sampler configured at a higher probability (`10%`, `50%`) MUST also select that item.
- **Multi-tier sub-trace completeness**: Because decisions are consistent across probabilities, multi-tier deployments can sample at increasing rates down the call graph (for example, `1%` at frontend collectors, `10%` at mid-tier collectors, `50%` at backend collectors) while guaranteeing:
  - `1%` of end-to-end traces are complete,
  - `10%` are sub-trace complete from the second tier downward, and
  - `50%` are sub-trace complete at the backend tier.

## 3. Randomness Sources & Sampling Modes (`hash_seed`, `equalizing`, `proportional`)

| Signal / Mode                                  | Randomness Source                                                                      | Behavior & Caveats                                                                                                                                                                                                                                                                                                                        |
| ---------------------------------------------- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Traces**                                     | Always `TraceID`                                                                       | Deterministic decision per trace; preserves consistent grouping across spans.                                                                                                                                                                                                                                                             |
| **Logs (`hash_seed` mode)**                    | `attribute_source: traceID` (default) or `attribute_source: record` + `from_attribute` | Falls back to hashing `from_attribute` when `attribute_source` is `record` or `TraceID` is absent.                                                                                                                                                                                                                                        |
| **Logs (`equalizing` / `proportional` modes)** | W3C `TraceID` or 14-hex-char `sampling.randomness` string attribute                    | **Runtime caveat**: `equalizing` and `proportional` modes read only `sampling.randomness` and `TraceID` -- they ignore `from_attribute` at runtime. Traceless logs lacking `sampling.randomness` are dropped and counted under `otelcol_processor_probabilistic_sampler_count_logs_sampled{policy="missing_randomness",sampled="false"}`. |

## 4. Operational Guidelines for Multi-Tier Pipelines

1. **Avoid chaining two `hash_seed` tiers**: When composing multi-stage probabilistic sampling, stamp W3C `tracestate` / `sampling.randomness` at the edge `hash_seed` tier (or via upstream OTTL SHA-256 derivation) and switch downstream tiers to `mode: equalizing` or `mode: proportional` so adjusted counts remain accurate.
2. **Monitor `missing_randomness` on log pipelines**: Whenever running `equalizing` or `proportional` on logs that include un-traced background workers, verify `otelcol_processor_probabilistic_sampler_count_logs_sampled` so traceless logs are not silently dropped at 100%.
3. **Order probabilities from lowest at edge to highest at backend**: Maintaining $p_{ ext{child}} \ge p_{ ext{parent}}$ preserves sub-trace completeness across independent collectors without needing cross-collector state sharing.
