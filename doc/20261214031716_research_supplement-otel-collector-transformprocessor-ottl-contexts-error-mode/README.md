# Research Supplement: OpenTelemetry Collector Transform Processor & OTTL Contexts

- **Batch**: `21513-b139` (`code-producer-seat`)
- **Track / Cells**: Track G (`G181`-`G183`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Transform Processor configuration model, OTTL (OpenTelemetry Transformation Language) signal-scoped path prefixes, statement ordering, and `error_mode` semantics from the official [OpenTelemetry Collector Contrib `transformprocessor` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/transformprocessor/README.md).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Signal-Scoped Statement Sections & Valid OTTL Path Prefixes

- **Ordered Execution**: The Transform Processor modifies incoming telemetry by executing configured OTTL statements **in the exact order listed**, where each statement can invoke functions and optional `where` conditions to mutate or enrich fields.
- **Strict Path Prefix Scoping**: Statements are grouped under signal-specific sections (`trace_statements`, `metric_statements`, `log_statements`, `profile_statements`, with profiles controlled by the `processor.transform.enableProfiles` feature gate, enabled by default). Each signal permits only its matching OTTL path prefixes:
  - `trace_statements`: `resource`, `scope`, `span`, `spanevent`.
  - `metric_statements`: `resource`, `scope`, `metric`, `datapoint`, `exemplar`.
  - `log_statements`: `resource`, `scope`, `log`.
  - `profile_statements`: `resource`, `scope`, `profile`.
  - Cross-signal paths (such as referencing `span.attributes` inside `log_statements`) are invalid and rejected.

### 2.2 Basic vs. Advanced Config & `error_mode`

- **Basic vs. Advanced Statement Objects**: Basic config accepts flat lists of OTTL statement strings (inferring context from path prefixes), whereas advanced config accepts structured objects (`context`, `statements`, per-group `error_mode` / conditions) to scope execution explicitly (for example, `context: datapoint` copying `resource.attributes[...]` into datapoint attributes).
- **`error_mode` Handling**: `error_mode` governs how runtime evaluation errors (such as regex/parse failures or type mismatches) affect pipeline execution -- `ignore` logs/skips the failing statement so telemetry continues flowing, whereas `propagate` fails the batch and returns the error upstream to the receiver/caller.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                                | Guardrail                                                                                                                 |
| ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| Collector startup failure from mismatched OTTL paths   | Referencing `span.*` or `datapoint.*` paths inside `log_statements`                                       | Validate Collector YAML in CI against the strict per-signal path-prefix table before rollout                              |
| Entire telemetry batch dropped on one malformed record | Setting `error_mode: propagate` on permissive parsing rules (e.g., `ParseJSON` over untrusted log bodies) | Use `error_mode: ignore` for best-effort enrichment/parsing and reserve `propagate` for strict redaction/compliance gates |
| Order-dependent attribute overwrites                   | Placing a fallback `set(...)` statement after a more specific enrichment rule without a `where` guard     | Order statements from coarse defaults to specific overrides and guard destructive writes with `where` predicates          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [OpenTelemetry Collector Transform Processor (`transformprocessor/README.md`) -- GitHub](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/transformprocessor/README.md)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Collector startup failure from mismatched OTTL paths | Referencing `span.*` or `datapoint.*` paths inside `log_statements` | Validate Collector YAML in CI against the strict per-signal path-prefix table before rollout |
  | Order-dependent attribute overwrites | Placing a fallback `set(...)` statement after a more specific enrichment rule without a `where` guard | Order statements from coarse defaults to specific overrides and guard destructive writes with `where` predicates |
