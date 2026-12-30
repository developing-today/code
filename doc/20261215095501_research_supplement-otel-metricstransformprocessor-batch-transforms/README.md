# OpenTelemetry Collector `metricstransformprocessor`: Intra-Batch Metric Transforms

- **Track / Cells**: Track G (`G262`, `G263`, `G264`)
- **Batch**: `21513-b200` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Matching Modes and Top-Level Actions

The OpenTelemetry Collector Contrib **Metrics Transform Processor** (`metricstransformprocessor`) rewrites metric descriptors, labels, values, and data types using ordered transformation rules matched by either `strict` equality or `regexp` patterns (with regex capture-group expansion via `$${1}` / `$${name}` and collector version interpolation via `{{version}}`):

- **`update`**: Mutates each matched metric in place.
- **`insert`**: Clones the matched metric and applies operations to the copy (for example, deriving `host.cpu.utilization` from `host.cpu.usage` while retaining the source series).
- **`combine`**: Merges all data points from a set of matching metrics into a single newly inserted metric and removes the original matching metrics.

## 2. Supported Operations and Batch-Scope Boundary

Within each matched rule, ordered `operations` support:

1. **Metric & label rewriting**: Rename metrics, add constant labels (`add_label`), rename label keys, rename specific label values, or delete data points matching a label value.
2. **Value & type adjustments**: Toggle numeric data types (e.g., `int` to `double`) and scale point values (for example, multiplying seconds by `1000` to emit milliseconds).
3. **Label-set and label-value aggregation**: Aggregate points across dropped label keys (e.g., averaging points per remaining `state` label) or combine selected label values (e.g., summing `user` and `system` into `used`).
4. **Intra-batch scope limitation**: `metricstransformprocessor` operates strictly **within a single incoming batch of metrics**. It does not maintain cross-batch state and is therefore unsuitable for aggregating metrics arriving from multiple independent nodes or clients.
5. **Comparison with `attributesprocessor`**: For simple metric attribute key-value edits, `attributesprocessor` (or OTTL `transformprocessor`) is preferred because it operates directly on the native OpenTelemetry data model; `metricstransformprocessor` remains useful when `combine`, data-type toggling, scaling, or intra-batch label aggregations are required.

## 3. Primary Sources

- OpenTelemetry Collector Contrib -- `metricstransformprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/metricstransformprocessor/README.md
