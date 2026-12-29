# Research Supplement: OpenTelemetry Collector `filterprocessor` -- OTTL Drop Conditions & `error_mode`

- **Batch**: `21513-b143` (`code-producer-seat`)
- **Track / Cells**: Track G (`G187`-`G189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes OpenTelemetry Collector `filterprocessor` behavior -- specifically OR-ed OTTL drop conditions across signals, automatic context inference vs. advanced condition objects, `error_mode` failure handling, and throughput observability metrics -- from the official [OpenTelemetry Collector Contrib `filterprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/filterprocessor/README.md).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Signal-Scoped OR-ed OTTL Drop Conditions

- **Drop-on-Any-Match (`OR`)**: The `filterprocessor` drops spans, span events, metrics, datapoints, logs, or profiles whenever **any** configured OTTL condition evaluates to true (entries in `<trace|metric|log|profile>_conditions` are implicitly **OR-ed** together; compound logic uses OTTL `and`, `or`, and `()` within a condition string).
- **Basic vs. Advanced Configuration**: Basic config takes a flat list of OTTL condition strings where the processor's context inferrer automatically selects the OTTL context from path prefixes (e.g., `resource` -> `scope` -> `log`). Advanced config accepts structured objects (`context`, per-group `error_mode`, `conditions`) when explicit context scoping or per-group error handling is needed.

### 2.2 `error_mode` Semantics & Processor Metrics

- **Three `error_mode` Values** (top-level default `ignore` in upstream `filterprocessor`, overridable per advanced condition group):
  - **`ignore` (recommended default)**: Ignores errors returned by an OTTL condition, logs them, and continues evaluating subsequent conditions.
  - **`silent`**: Ignores errors without logging and continues to the next condition.
  - **`propagate`**: Returns the evaluation error up the pipeline, causing the **entire payload to be dropped** from the Collector.
- **Observability Metrics**: The processor emits `otelcol_processor_incoming_items` and `otelcol_processor_outgoing_items` (tagged with `otel.signal` and `processor`) so operators can track drop rates per signal and per filter instance.

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                                                                   | Guardrail                                                                                                                        |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| Entire telemetry batch dropped on one malformed attribute | Setting `error_mode: propagate` on a filter condition that parses optional or untrusted fields                               | Keep `error_mode: ignore` (or `silent` on noisy debug paths) and reserve `propagate` strictly for fail-closed compliance filters |
| Accidentally dropping more telemetry than intended        | Splitting two criteria across separate list entries in `*_conditions` (which are OR-ed) instead of combining them with `and` | Combine conjunctive drop predicates into a single OTTL expression using `and` and parentheses `()`                               |
| Silent over-filtering hides production outages            | Deploying new drop rules without monitoring drop ratio                                                                       | Alert on anomalies in `otelcol_processor_incoming_items` vs. `otelcol_processor_outgoing_items` per `otel.signal`                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [OpenTelemetry Collector Filter Processor (`filterprocessor/README.md`) -- GitHub](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/filterprocessor/README.md)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Entire telemetry batch dropped on one malformed attribute | Setting `error_mode: propagate` on a filter condition that parses optional or untrusted fields | Keep `error_mode: ignore` (or `silent` on noisy debug paths) and reserve `propagate` strictly for fail-closed compliance filters |
  | Accidentally dropping more telemetry than intended | Splitting two criteria across separate list entries in `*_conditions` (which are OR-ed) instead of combining them with `and` | Combine conjunctive drop predicates into a single OTTL expression using `and` and parentheses `()` |
  | Silent over-filtering hides production outages | Deploying new drop rules without monitoring drop ratio | Alert on anomalies in `otelcol_processor_incoming_items` vs. `otelcol_processor_outgoing_items` per `otel.signal` |
