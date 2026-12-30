# Track G Supplement (G88-G90): Prometheus Alerting Rules, for / keep_firing_for & Flapping Control

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry & Diagnostics) -- `G88`, `G89`, `G90`
- **Created**: 2026-12-12T16:12:00Z

## 1. Scope & Motivation

Prometheus evaluates alerting rules on each rule-group interval and sends
firing alerts to Alertmanager. Without hysteresis controls, transient scrape
glitches, single-eval threshold crossings, or brief telemetry dropouts cause
alerts to flap between `firing` and `resolved`, triggering pager fatigue and
premature incident closure. Prometheus provides two complementary duration
clauses -- `for` (pending-to-firing debounce) and `keep_firing_for`
(firing-to-resolved hysteresis) -- to stabilize the alert state machine.

## 2. Alert Lifecycle: `inactive` -> `pending` -> `firing` (`G88`)

```yaml
groups:
  - name: service-alerts
    rules:
      - alert: HighRequestLatency
        expr: job:request_latency_seconds:mean5m{job="api"} > 0.5
        for: 10m
        keep_firing_for: 5m
        labels:
          severity: page
        annotations:
          summary: "High request latency on {{ $labels.job }}"
```

| Clause                | State Transition Controlled                                                                                                  | Effect When Omitted                                                                               |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| **`for`**             | Delays transition from **`pending`** to **`firing`** until the `expr` remains continuously active for the specified duration | Alert transitions straight to `firing` on the very first evaluation that returns a vector element |
| **`keep_firing_for`** | Holds an already-**`firing`** alert active for the specified duration after the `expr` stops matching                        | Alert deactivates immediately on the first evaluation where `expr` returns empty                  |
| **`labels`**          | Attaches/overwrites routing labels (e.g., `severity`, `team`) used by Alertmanager grouping/routing                          | Inherits only the expression's output label set (plus any group-level `labels`)                   |
| **`annotations`**     | Attaches human-facing templated metadata (`summary`, `description`, `runbook_url`)                                           | Not used for alert identity/deduplication; safe to template dynamic values like `{{ $value }}`    |

## 3. Flapping Prevention & Label-Identity Pitfalls (`G89`)

- **Why `keep_firing_for` Matters**: If a failing service briefly drops
  metrics (scrape timeout or pod crash-loop) so `expr` returns an empty vector
  for one scrape interval, an alert without `keep_firing_for` sends a **false
  resolution** and resets its `for` timer. `keep_firing_for` bridges brief data
  gaps and threshold oscillations cleanly.
- **Never Put Volatile Values in `labels`**: Prometheus identifies each alert
  instance by its `(alertname, labels...)` set. Embedding `{{ $value }}` or
  timestamps inside `labels` spawns a brand-new alert instance on every
  evaluation, breaking deduplication and resetting `for` timers. Keep dynamic
  values strictly in `annotations`.
- **Evaluate Against Recording Rules**: Point alerting `expr` at pre-computed
  recording rules (`job:request_latency_seconds:mean5m`) when the same
  aggregation drives dashboards and multiple alerts.

## 4. Operational Alerting Checklist (`G90`)

- **Pair `for` + `keep_firing_for` on Threshold Alerts**: Set `for` to at least
  2-3 evaluation intervals (e.g., `5m-10m` on `1m` eval) to absorb single-scrape
  blips, and set `keep_firing_for` (`2m-5m`) to suppress false resolutions.
- **Guard Against Silent Scrape Failure**: Threshold alerts (`rate(errors) > X`)
  do not fire when a target disappears completely; pair them with `up == 0` or
  `absent_over_time(...)` dead-man checks.

## 5. Primary References

- Prometheus Official Documentation -- Alerting Rules (`for`, `keep_firing_for`, `labels`, `annotations`):
  https://prometheus.io/docs/prometheus/latest/configuration/alerting_rules/
