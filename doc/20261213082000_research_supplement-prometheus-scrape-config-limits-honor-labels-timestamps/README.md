# Research Supplement: Prometheus Scrape Configuration & Ingestion Limits (`scrape_config`, `honor_labels`, `honor_timestamps`)

- **Batch**: `21513-b101` (`code-producer-seat`)
- **Track / Cells**: Track G (`G130`-`G132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Prometheus `global` and `<scrape_config>` ingestion limits, timing constraints, and label/timestamp conflict handling from the official [Prometheus Configuration Reference](https://prometheus.io/docs/prometheus/latest/configuration/configuration/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Scrape Timing & Ingestion Blast-Radius Limits

Every `<scrape_config>` inherits defaults from `global` and can override them per job:

- **`scrape_interval` & `scrape_timeout`**: Defaults are `1m` and `10s`. `scrape_timeout` **cannot be greater than `scrape_interval`**; exceeding it fails configuration validation.
- **`body_size_limit`** (default `0` = unlimited, e.g., `100MB`): Uncompressed HTTP response bodies larger than this limit fail the scrape immediately before full sample ingestion (experimental).
- **`sample_limit`** (default `0`): Per-scrape cap on the number of scraped samples accepted post `metric_relabel_configs`; exceeding it marks the entire scrape failed rather than partially ingesting.
- **Label Cardinality & Length Caps** (all default `0`, evaluated **post `metric_relabel_configs`**):
  - `label_limit`: Max labels per sample.
  - `label_name_length_limit` / `label_value_length_limit`: Max length of label names and values per sample.
  - Violating any of these on a single sample causes the **entire scrape** to be treated as failed.
- **`target_limit`** (default `0`, experimental): Cap per `scrape_config` on unique targets remaining after target relabeling. If exceeded, Prometheus marks targets failed without scraping them.
- **`native_histogram_bucket_limit`** (default `0`): Caps buckets per native histogram; combined with `native_histogram_min_bucket_factor`, Prometheus reduces histogram resolution until bucket counts fit within the limit rather than dropping the whole scrape.

### 2.2 Label & Timestamp Conflict Semantics

- **`honor_labels`** (default `false`): Controls how Prometheus resolves collisions between target-exposed labels and server-attached labels (`job`, `instance`, service-discovery labels). With `false`, Prometheus prefixes the scraped label with `exported_` and preserves server-attached labels; setting `true` trusts target-supplied labels (intended for federation or Pushgateway, never untrusted workloads).
- **`honor_timestamps`** (default `true`): Controls whether Prometheus uses explicit timestamps emitted by the target (`true`) or replaces them with the scrape timestamp (`false`). Setting `honor_timestamps: false` protects TSDB ingestion against targets with skewed clocks or stale cached timestamps.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                      | Guardrail                                                                                                |
| -------------------------------------------------------- | ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Cardinality explosion OOM-kills Prometheus               | Unbounded `sample_limit` / `body_size_limit` on multi-tenant or high-churn jobs | Set explicit `sample_limit`, `body_size_limit`, and `label_value_length_limit` on every `scrape_config`  |
| Target spoofs `job` or `instance` labels                 | Enabling `honor_labels: true` on non-federated application endpoints            | Keep `honor_labels: false` by default; reserve `true` strictly for trusted federation / Pushgateway jobs |
| Out-of-order / rejected samples from exporter clock skew | Target emits stale or future timestamps with `honor_timestamps: true`           | Set `honor_timestamps: false` unless target-side timestamps are strictly required and synchronized       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Configuration -- Prometheus Official Documentation](https://prometheus.io/docs/prometheus/latest/configuration/configuration/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cardinality explosion OOM-kills Prometheus | Unbounded `sample_limit` / `body_size_limit` on multi-tenant or high-churn jobs | Set explicit `sample_limit`, `body_size_limit`, and `label_value_length_limit` on every `scrape_config` |
  | Target spoofs `job` or `instance` labels | Enabling `honor_labels: true` on non-federated application endpoints | Keep `honor_labels: false` by default; reserve `true` strictly for trusted federation / Pushgateway jobs |
  | Out-of-order / rejected samples from exporter clock skew | Target emits stale or future timestamps with `honor_timestamps: true` | Set `honor_timestamps: false` unless target-side timestamps are strictly required and synchronized |
