# Research Supplement: OpenTelemetry `probabilisticsamplerprocessor` & OTEP-235 Consistent Probability Sampling

- **Batch**: `21513-b188` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G247`-`G249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [OpenTelemetry Collector Contrib `probabilisticsamplerprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/probabilisticsamplerprocessor/README.md) and the [OneUptime analysis on compounded log loss in OTel collector sampling](https://oneuptime.com/blog/post/2026-12-07-detect-compounded-log-loss-app-logger-otel-collector-sampling/view), covering stateless head sampling for traces and logs under OTEP-235.

## 2. Stateless Sampling & OTEP-235 Multi-Tier Consistency (`G247`)

- **Spans and logs without state**: `probabilisticsamplerprocessor` performs stateless per-request sampling on spans and log records, using `TraceID` randomness for traces and configurable `attribute_source` (`traceID` or `record`, with `from_attribute`) for logs.
- **Consistent probability sampling across tiers**: Under OTEP-235 (56-bit consistent threshold `th` / `sampling.threshold`), multi-tier collector pipelines (for example, 50% at edge -> 10% at regional -> 1% at central) preserve sub-trace completeness: any trace surviving a stricter downstream threshold is guaranteed to have survived looser upstream thresholds.
- **Priority override**: Spans carrying `sampling.priority` can explicitly force 0% (drop) or 100% (keep) decisions independent of the configured percentage.

## 3. Sampling Modes: `equalizing`, `proportional`, & `hash_seed` (`G248`)

- **`proportional` mode**: Multiplies incoming sampling probability by the processor's configured rate, adjusting the OTEP-235 threshold (`th`) accordingly for accurate downstream count estimation.
- **`equalizing` mode**: Brings already-sampled streams up to a uniform target threshold without further thinning items that already meet or exceed that threshold, preventing unintended compounding across heterogeneous producers.
- **`hash_seed` mode**: Uses legacy hash-based sampling seeded by `hash_seed` when backwards compatibility with older non-OTEP-235 deployments is required.

## 4. `fail_closed` Traps & Compounded Log Loss (`G249`)

- **Silent double-sampling hazard**: If an application logger performs naive random sampling and manually stamps `sampling.threshold` without adhering to OTEP-235 `TraceID`-consistent randomness, the collector's `probabilisticsamplerprocessor` can reject records with `ErrInconsistentArrivingTValue` or `ErrThresholdInUse`, silently compounding log loss.
- **`fail_closed: true` and `missing_randomness`**: When `fail_closed: true` is enabled on log pipelines whose records lack a `TraceID`, records without randomness are dropped (`missing_randomness`). Configuring `attribute_source: record` with a stable fallback attribute such as `from_attribute: log.record.uid` avoids accidental drops on non-traced logs.

## 5. Actionable Engineering Takeaways

1. **Use `mode: equalizing` at aggregation tiers when upstream services sample at different rates**: Avoids accidental multiplicative thinning while preserving OTEP-235 adjusted-count accuracy.
2. **Do not hand-stamp `sampling.threshold` from naive RNG app loggers**: Either delegate sampling to an OTEP-235-compliant SDK/collector or omit `th` so the collector does not drop records on `ErrInconsistentArrivingTValue`.
3. **Configure `from_attribute: log.record.uid` for non-traced log pipelines under `fail_closed: true`**: Prevents silent `missing_randomness` drops for background and startup logs that have no `TraceID`.

## 6. References

- [OpenTelemetry Collector Contrib: `probabilisticsamplerprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/probabilisticsamplerprocessor/README.md)
- [OneUptime: Detecting Compounded Log Loss Between App Loggers and OTel Collector Sampling](https://oneuptime.com/blog/post/2026-12-07-detect-compounded-log-loss-app-logger-otel-collector-sampling/view)
