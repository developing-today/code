# OpenTelemetry Collector `metricstransformprocessor` -- Within-Batch Metric Transforms

- **Track / Cells**: Track G (`G445`, `G446`, `G447`)
- **Batch**: `21513-b337` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/metricstransformprocessor/README.md

## 1. Batch-Scoped Semantics and Action Modes

`metricstransformprocessor` renames metrics, modifies label keys/values, scales values, toggles int/double data types, and aggregates data points strictly **within a single incoming batch of metrics**. Because it does not aggregate across batches, it is not suitable for cross-node or cross-client rollups.

- **`update`**: Modifies matching metrics in place.
- **`insert`**: Clones matching metrics and applies transformations to the newly inserted copy.
- **`combine`**: Merges all data points from matching metrics into a single new metric and removes the original matched metrics.

## 2. Filtering, Substitution, and Aggregation Constraints

- **Matching**: Supports strict name matching or `match_type: regexp` with capturing-group expansion using doubled dollar syntax (`$${1}`) to avoid collector environment-variable expansion. Label values also support `{{version}}` substitution for the collector's version string.
- **Label aggregation (`aggregate_labels` / `aggregate_label_values`)**: Aggregates points across label sets or merges specific label values (e.g., summing `user` + `system` into `used`). For histogram and exponential histogram metrics, **only `sum` aggregation** is supported.
- **Relation to `attributesprocessor`**: For simple metric attribute key-value edits, `attributesprocessor` is preferred because it operates directly on the native OpenTelemetry data model; `metricstransformprocessor` remains useful when metric-level cloning, combining, scaling, or within-batch label aggregation is needed.
