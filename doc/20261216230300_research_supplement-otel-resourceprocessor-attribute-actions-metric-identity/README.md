# OpenTelemetry Collector `resourceprocessor`: Resource Attribute Actions and Metric Identity Hazards

- **Track / Matrix Cells**: Track G (`G358`-`G360`)
- **Batch**: `21513-b272` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [OpenTelemetry Collector Contrib -- Resource Processor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/resourceprocessor/README.md)

## 1. Purpose and Supersedence Status

The OpenTelemetry Collector `resourceprocessor` applies ordered mutations to resource-level attributes across traces, metrics, and logs. Upstream notes that `resourceprocessor` has been superseded by `transformprocessor` (OTTL) for new pipelines, but it remains widely deployed in existing collector configurations and migration paths.

## 2. Supported Attribute Actions and `default_value`

Each rule under `processors.resource.attributes` specifies a target `key`, an `action`, and an optional source (`value`, `from_attribute`, or context value):

| Action    | Behavior                                                                      |
| --------- | ----------------------------------------------------------------------------- |
| `insert`  | Inserts `key`/`value` only when `key` does not already exist on the resource. |
| `update`  | Overwrites an existing `key` with a new value; no-op if `key` is absent.      |
| `upsert`  | Inserts if missing or updates if present.                                     |
| `delete`  | Removes the specified attribute key from the resource.                        |
| `hash`    | Replaces an existing attribute value with its SHA-256 hash.                   |
| `extract` | Extracts capture groups from an existing value using a regular expression.    |

When sourcing from `from_attribute` or a context value, `default_value` provides a fallback if the primary source is absent, preventing incomplete pipelines or missing-key failures.

## 3. Metric Stream Identity Conflict Hazard

Adding new resource attributes to metrics is safe, whereas deleting or overwriting distinguishing resource attributes (such as `k8s.pod.name`) can corrupt cumulative counters and histograms:

- **Mechanism**: Resource attributes form part of a metric stream's identity. If two pods (`checkout-a` and `checkout-b`) emit monotonic counter series `1000, 1010, 1020` and `50, 60, 70` for `http.server.requests`, deleting `k8s.pod.name` collapses both streams onto the same identity (`service.name=checkout`).
- **Symptom**: Downstream backends receive interleaved values (`1000, 50, 1010, 60, 1020, 70`) and interpret every drop (`1000 -> 50`) as a spurious counter reset, distorting rate and total calculations.

## 4. Operational and Migration Checklist

- Never `delete` or normalize high-cardinality identifying resource attributes (`k8s.pod.name`, `host.id`, `service.instance.id`) on cumulative metric pipelines without explicit pre-aggregation.
- For new deployments or complex conditional rules, migrate `resourceprocessor` rules to `transformprocessor` OTTL statements while preserving the same metric-identity invariants.
  | Action | Behavior |
  |---|---|
  | `insert` | Inserts `key`/`value` only when `key` does not already exist on the resource. |
  | `update` | Overwrites an existing `key` with a new value; no-op if `key` is absent. |
  | `upsert` | Inserts if missing or updates if present. |
  | `delete` | Removes the specified attribute key from the resource. |
  | `hash` | Replaces an existing attribute value with its SHA-256 hash. |
  | `extract` | Extracts capture groups from an existing value using a regular expression. |
