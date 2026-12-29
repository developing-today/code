# Research Supplement: Prometheus Pushgateway -- Grouping Keys, `PUT`/`POST`/`DELETE` & Staleness Pitfalls

- **Batch**: `21513-b107` (`code-producer-seat`)
- **Track / Cells**: Track G (`G139`-`G141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the API semantics, grouping-key encoding, timestamp behavior, and operational failure patterns of Prometheus Pushgateway from the [Prometheus Pushgateway Repository Documentation](https://github.com/prometheus/pushgateway) and [Prometheus Pushgateway in Production](https://perun.au/insights/prometheus-pushgateway-production/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Narrow Intended Scope & Scrape-Time Timestamps

- **Ephemeral Batch Jobs Only**: Pushgateway exists strictly to let short-lived batch or cron jobs (which exit before Prometheus can scrape them) expose service-level metrics for Prometheus to scrape.
- **Scrape-Time Timestamps**: Pushgateway does **not** preserve client-pushed timestamps; Prometheus attaches its own **scrape timestamp** when scraping Pushgateway. To record when a job actually finished, jobs must push an explicit gauge metric (e.g., `job_last_success_unixtime`) rather than relying on sample timestamps.
- **Durability Caveat**: Pushgateway provides no strong persistence guarantee across crashes (even when an optional persistence file is configured).

### 2.2 Grouping Keys & `@base64` Path Encoding

Metrics are managed in groups identified by a **grouping key** encoded in the URL path `/metrics/job/<JOB_NAME>{/<LABEL_NAME>/<LABEL_VALUE>}` (where `job` MUST be the first label):

- **Slash & Empty-Value Encoding**: Label values containing `/` (e.g., `/var/tmp`) or empty strings (`""`) cannot be placed literally in URL path segments. Pushgateway supports URL-safe base64 encoding by suffixing the label name with `@base64` (e.g., `/path@base64/L3Zhci90bXA`, or `/first_label@base64/=/` for an empty label value).

### 2.3 `PUT` vs `POST` vs `DELETE` Semantics

- **`PUT`**: Replaces **all** metrics under the specified grouping key (an empty body deletes all metrics for that key while still updating `push_time_seconds`).
- **`POST`**: Replaces only metrics sharing the same metric name within that grouping key, preserving other metric names in the group.
- **`DELETE`**: Queues deletion of all metrics under the grouping key, returning HTTP **`202 Accepted`** (deleting an empty/missing key is a no-op). Request ordering across `PUT`/`POST`/`DELETE` is preserved once acknowledged.

### 2.4 Persistent Staleness Trap

Unlike native Prometheus scrape targets (which automatically go stale when a target disappears), Pushgateway retains pushed metrics **indefinitely** until overwritten, explicitly deleted via `DELETE`, or lost on restart. Forgotten grouping keys cause dashboards and alerts to display stale values from completed jobs for days or weeks, and unique per-run IDs in grouping keys cause unbounded cardinality growth.

## 3. Architecture & Operational Guardrails

| Hazard                                    | Root Cause                                                        | Guardrail                                                                                                       |
| ----------------------------------------- | ----------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Stale batch metrics persist indefinitely  | Pushgateway never auto-expires metrics after a job exits          | Issue `DELETE /metrics/job/<job>/<labels>` on job teardown or alert on `time() - push_time_seconds`             |
| Unbounded cardinality / memory exhaustion | Putting unique `run_id` or timestamp values into the grouping key | Keep grouping keys bounded (e.g., `job` + stable `instance`/worker role) and never use per-run IDs              |
| Concurrent job runs overwrite each other  | Multiple instances pushing with `PUT` to the same grouping key    | Include a distinguishing `instance` label in the grouping key or use `POST` when updating disjoint metric names |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Prometheus Pushgateway -- Official GitHub Documentation](https://github.com/prometheus/pushgateway)
- [Prometheus Pushgateway in Production: Five Failure Patterns -- Perun Engineering](https://perun.au/insights/prometheus-pushgateway-production/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Stale batch metrics persist indefinitely | Pushgateway never auto-expires metrics after a job exits | Issue `DELETE /metrics/job/<job>/<labels>` on job teardown or alert on `time() - push_time_seconds` |
  | Unbounded cardinality / memory exhaustion | Putting unique `run_id` or timestamp values into the grouping key | Keep grouping keys bounded (e.g., `job` + stable `instance`/worker role) and never use per-run IDs |
  | Concurrent job runs overwrite each other | Multiple instances pushing with `PUT` to the same grouping key | Include a distinguishing `instance` label in the grouping key or use `POST` when updating disjoint metric names |
