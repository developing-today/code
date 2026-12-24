# OpenTelemetry Collector `attributesprocessor`: Ordered Attribute Actions, Filtering, and Transform Migration

- **Track / Cells**: Track G (`G352`-`G354`)
- **Batch**: `21513-b267`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

The OpenTelemetry Collector Contrib **`attributesprocessor`** modifies record-level attributes on spans, logs, and metric data points (distinct from `resourceprocessor`, which mutates wrapping Resource attributes). It executes an ordered list of declarative actions, optionally scoped by `include` and `exclude` match filters.

Per the upstream component README and `opentelemetry-collector-contrib#53603`, **`attributesprocessor` has been superseded by `transformprocessor`** (powered by OTTL), with sunsetting proposed upstream. Understanding its exact action semantics and edge cases is essential both for maintaining existing Collector pipelines and for migrating cleanly to `transformprocessor`.

## Supported Actions (Executed Strictly in Config Order)

1. **`insert`**: Adds `key` only when it does not already exist on the signal record.
2. **`update`**: Overwrites `key` only when it already exists.
3. **`upsert`**: Inserts `key` if absent or updates it if present.
   - For `insert`, `update`, and `upsert`, `key` and one value source (`value`, `from_attribute`, `from_context`, or `default_value`) are required.
   - `from_context` can read inbound request metadata (`metadata.<header>`) or `client.address`; multi-value context entries are joined with `;`.
   - `default_value` supplies a fallback when the primary `from_attribute` or `from_context` lookup is missing.
4. **`delete`**: Permanently removes attributes matching an exact `key` and/or a regex `pattern`. Because deletion mutates telemetry in-pipeline, downstream processors and exporters can no longer inspect removed attributes.
5. **`hash`**: Replaces an existing attribute value with its **SHA2-256** digest, preserving cross-span/cross-log correlation while stripping raw values. Note that unsalted hashing of low-entropy identifiers (such as sequential integers) remains vulnerable to dictionary reversal.
6. **`extract`**: Applies a regular expression with named capture groups (`pattern`) to the string value of `key` and writes each named group to a target attribute (overwriting existing targets while leaving the source `key` untouched).
7. **`convert`**: Coerces an existing attribute value to `converted_type` (`int`, `double`, or `string`).

## Include/Exclude Match Filtering

`attributesprocessor` supports `include` and `exclude` blocks with required `match_type` (`strict` or `regexp`) across:

- `services`, `span_names`, `metric_names`
- `resources` (matches if at least one listed resource key/value matches)
- `libraries` (matches instrumentation scope libraries)
- `attributes` (all listed attribute conditions must evaluate true for a match)

## Metric Caveats and Migration to `transformprocessor`

- **Metric Scope Boundary**: While `attributesprocessor` handles simple metric data point attribute edits, it does not rename metrics, drop data points, rescale values, or aggregate across label sets. Deleting or mutating identity attributes on metric data points without aggregation can introduce duplicate-series collisions.
- **Migration Path**: New pipelines should prefer `transformprocessor` with OTTL statements (`set`, `delete_key`, `delete_matching_keys`, `SHA256`, `extract_patterns`), which unifies resource, scope, and record-level attribute transformations and avoids maintaining deprecated `attributesprocessor` blocks.

## Primary Sources

- [OpenTelemetry Collector Contrib: attributesprocessor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/attributesprocessor/README.md)
- [OpenTelemetry Collector Contrib Issue #53603: Proposed Sunsetting of Attributes Processor](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/53603)
