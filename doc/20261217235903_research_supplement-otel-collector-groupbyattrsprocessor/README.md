# OpenTelemetry Collector `groupbyattrsprocessor`: Resource Promotion, Compaction Mode, and Pipeline Pairing

- **Batch**: `21513-b321` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G424`-`G426`)
- **Primary Source**: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/groupbyattrsprocessor
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Role in OTLP Telemetry Pipelines

The `groupbyattrsprocessor` restructures the OpenTelemetry Protocol (OTLP) hierarchy by re-associating spans, log records, and metric data points under `Resource` containers that match a configured set of attribute keys.

It operates synchronously and **statelessly** in a single pass over each incoming batch, without persisting cross-batch state.

## 2. Operating Modes (`keys` Configuration)

The processor configuration exposes `keys` (`GroupByKeys []string` via `mapstructure:"keys"`):

| Mode                | Configuration                               | Behavior                                                                                                                                                                                                                                                                                                                           |
| ------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Grouping mode**   | `keys` contains one or more attribute names | Scans every span, log record, or metric data point for the listed attributes, promotes matching attributes to the `Resource` level (merging with existing Resource attributes), removes the promoted grouping attributes from metric data points, and groups matching records under a shared `Resource` and `InstrumentationScope` |
| **Compaction mode** | `keys` is empty or omitted                  | Moves no attributes between levels; merges duplicate `Resource` and `InstrumentationScope` containers that already have identical attribute sets                                                                                                                                                                                   |

If a processed span, log record, or metric data point contains none of the configured grouping `keys`, it remains attached to its original `Resource` while duplicate instances of that `Resource` are still compacted.

## 3. Pipeline Composition and Ordering

- **Pair with `batch` processor**: Running `groupbyattrsprocessor` consecutively with `batch` reduces telemetry fragmentation, lowers memory and serialization overhead, and reduces the number of downstream export requests.
- **After `groupbytrace`**: Because `groupbytrace` reassembles traces across multiple incoming batches, it often produces fragmented duplicate `Resource` containers; placing `groupbyattrsprocessor` afterward compacts them cleanly.
- **Before `resource` processor**: `resource` only mutates attributes already at the Resource level, whereas `attributes` only mutates record-level attributes. Promoting keys first with `groupbyattrsprocessor` lets a downstream `resource` processor rename or normalize them.

## 4. Verification Checklist (Static Audit)

- Confirm `groupbyattrsprocessor` supports both grouping mode (non-empty `keys`, promoting attributes to `Resource`) and compaction mode (empty/omitted `keys`).
- Confirm promoted grouping attributes are removed from metric data points and matching `InstrumentationScope` collections are merged.
- Confirm stateless single-pass execution and recommended pairing with `batch` and `groupbytrace`.
