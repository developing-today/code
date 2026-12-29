# Track G Supplement (G82-G84): Prometheus Target & Metric Relabeling

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry & Diagnostics) -- `G82`, `G83`, `G84`
- **Created**: 2026-12-12T14:32:00Z

## 1. Scope & Motivation

High-cardinality metric explosion and noisy service-discovery targets are two of
the most common causes of Prometheus TSDB memory exhaustion and slow PromQL
queries. Prometheus provides two distinct relabeling stages -- `relabel_configs`
(pre-scrape target filtering and label rewriting) and `metric_relabel_configs`
(post-scrape, pre-ingestion sample filtering and label rewriting) -- using a
shared rule engine. Separating what belongs in target relabeling versus metric
relabeling keeps scrape load bounded and prevents runaway time-series churn.

## 2. Pipeline Stages: `relabel_configs` vs `metric_relabel_configs` (`G82`)

| Dimension                     | `relabel_configs` (Target Relabeling)                                                                                                       | `metric_relabel_configs` (Metric Relabeling)                                                                                        |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| **Execution Point**           | Before scraping each discovered target                                                                                                      | After scraping, as the last step before TSDB ingestion                                                                              |
| **Available Metadata Labels** | Service-discovery `__meta_*` labels, `__address__`, `__scheme__`, `__metrics_path__`, `__param_*`                                           | Exported metric labels plus `__name__` (and `__type__`/`__help__` only when `--enable-feature=metadata-relabeling` is enabled)      |
| **Auto-Generated Series**     | Dropping a target prevents scraping and suppresses `up`                                                                                     | Does **not** apply to automatically generated series such as `up` or `scrape_duration_seconds`                                      |
| **Primary Use Cases**         | Restricting scrape scope to tagged/annotated pods, rewriting `__address__`/`__metrics_path__`, promoting `__meta_*` tags into stable labels | Dropping expensive/noisy series (`drop`), stripping high-cardinality labels (`labeldrop`), or renaming inconsistent exported labels |

Key rule:

- Labels starting with `__` are removed after relabeling finishes. Any
  service-discovery `__meta_*` attribute that should survive into stored series
  must be explicitly copied into a non-`__` label during `relabel_configs`.

## 3. Core Relabel Actions & Cardinality Guardrails (`G83`)

| Action                    | Behavior                                                                                     | Cardinality / Safety Pattern                                                                                                                                          |
| ------------------------- | -------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `keep` / `drop`           | Retain or discard targets/series whose concatenated `source_labels` match `regex`            | Anchor regexes (`^(foo                                                                                                                                                | bar)$`) or rely on Prometheus's implicit full-string regex anchoring; filter early in `relabel_configs` to avoid unnecessary HTTP scrapes |
| `replace`                 | Match `regex` against concatenated `source_labels` and write `replacement` to `target_label` | Normalize environment/cluster labels or extract bounded path prefixes from raw labels                                                                                 |
| `labeldrop` / `labelkeep` | Remove or retain label names matching `regex`                                                | Never drop identifying labels without ensuring remaining label sets remain unique; dropping a distinguishing label causes duplicate-sample collisions within a scrape |
| `labelmap`                | Copy all labels whose names match `regex` to `replacement` names                             | Avoid broad `labelmap` rules over unconstrained Kubernetes annotations or cloud tags, which leak arbitrary user keys into TSDB cardinality                            |
| `hashmod`                 | Hash concatenated `source_labels` modulo `modulus` into `target_label`                       | Deterministic target sharding across horizontally scaled Prometheus replicas (`hashmod` + `keep` on shard index)                                                      |

## 4. Operational Checklist & Anti-Patterns (`G84`)

- **Drop Before Ingest, Not in Dashboards**: Filtering high-cardinality series in
  Grafana or PromQL does not reclaim TSDB head-block memory; drop unused
  high-cardinality series in `metric_relabel_configs` or disable them at the
  exporter.
- **Collision Guard on `labeldrop`**: Dropping a label such as `pod` or `id` in
  `metric_relabel_configs` without dropping or aggregating the series causes
  multiple samples in the same scrape to collide on identical label sets.
- **Guard `scrape_series_added` & `sample_limit`**: Pair `metric_relabel_configs`
  with per-job `sample_limit` and `label_limit` settings so a misbehaving
  exporter fails its scrape instead of exhausting TSDB memory.

## 5. Primary References

- Prometheus Official Configuration Reference (`relabel_configs` & `metric_relabel_configs`):
  https://prometheus.io/docs/prometheus/latest/configuration/configuration/
