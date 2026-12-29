# Research Supplement: Prometheus Alerting Rules -- `for`, `keep_firing_for` & Alert State

- **Batch**: `21513-b119` (`code-producer-seat`)
- **Track / Cells**: Track G (`G154`-`G156`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Prometheus alerting rule evaluation, `for` and `keep_firing_for` state transitions, runtime `ALERTS` series representation, and label/annotation templating from [Alerting Rules -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/configuration/alerting_rules/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Alert Lifecycle: `Pending`, `Firing`, `for` & `keep_firing_for`

- **Active Vector Elements**: Whenever an alerting rule's PromQL `expr` returns one or more instant-vector elements, an alert instance becomes active for each element's label set.
- **`for` Clause (Onset Hysteresis)**: When `for` is specified (e.g., `for: 10m`), Prometheus waits until the condition remains continuously active for that duration across consecutive rule evaluations before transitioning the alert from `pending` to `firing` and dispatching it to Alertmanager.
- **`keep_firing_for` Clause (Resolution Hysteresis)**: When `keep_firing_for` is specified (e.g., `keep_firing_for: 5m`), a `firing` alert remains in the `firing` state for the configured duration even after the underlying condition clears, preventing flapping notifications on intermittent threshold crossings.

### 2.2 Runtime Inspection (`ALERTS`) & Templating

- **Synthetic `ALERTS` Time Series**: Prometheus records active alert state in a synthetic `ALERTS{alertname=..., alertstate="pending"|"firing", ...}` time series with sample value `1` while the alert is active (`pending` or `firing`), and marks the series **stale** once the alert ceases to be active.
- **Labels vs. Annotations & Templating**: Rule `labels` define alert identity and Alertmanager routing keys; `annotations` carry longer human-readable descriptions and runbook links. Both support console templating with `$labels` (instance label map), `$externalLabels` (configured Prometheus external labels), and `$value` (evaluated expression value).

## 3. Architecture & Operational Guardrails

| Hazard                                                        | Root Cause                                                                                       | Guardrail                                                                                                          |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| Pager fatigue from flapping threshold alerts                  | Setting `for: 0s` and omitting `keep_firing_for` on noisy metrics                                | Pair an onset `for` duration (>= 2x `evaluation_interval`) with `keep_firing_for` to damp transient dips           |
| Alert identity churn and duplicate Alertmanager notifications | Embedding `$value` or high-cardinality volatile strings inside `labels` instead of `annotations` | Keep `labels` low-cardinality and stable for routing; place `$value` and diagnostic text strictly in `annotations` |
| Blind spots on alert frequency and MTTR                       | Not querying or recording the synthetic `ALERTS` series                                          | Monitor `ALERTS{alertstate="firing"}` to track firing duration, noise ratios, and alert-fatigue hotspots           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Alerting Rules -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/configuration/alerting_rules/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Pager fatigue from flapping threshold alerts | Setting `for: 0s` and omitting `keep_firing_for` on noisy metrics | Pair an onset `for` duration (>= 2x `evaluation_interval`) with `keep_firing_for` to damp transient dips |
  | Blind spots on alert frequency and MTTR | Not querying or recording the synthetic `ALERTS` series | Monitor `ALERTS{alertstate="firing"}` to track firing duration, noise ratios, and alert-fatigue hotspots |
