# Research Supplement: OpenTelemetry Collector `spanprocessor`

- **Batch**: `21513-b274`
- **Track / Cells**: Track G (`G361`-`G363`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Lifecycle Position

The OpenTelemetry Collector Contrib `spanprocessor` mutates trace span names, extracts structured attributes from high-cardinality span names, and updates span status fields in-flight.

**Migration Note**: Upstream OpenTelemetry Collector documentation notes that `spanprocessor` is superseded for new pipelines by `transformprocessor` using OpenTelemetry Transformation Language (OTTL). Maintaining an accurate reference for `spanprocessor` remains necessary when auditing legacy collector configs or migrating rules to OTTL without semantic regressions.

## 2. Core Operations and Semantics

### 2.1 Filtering (`include` / `exclude`)

Both `include` and `exclude` match blocks may be specified to scope which spans are mutated. Filtering evaluates before name or status mutations execute.

### 2.2 Renaming from Attributes (`name.from_attributes`)

Constructs a new span name by concatenating the string representations of listed span attribute keys joined by an optional `separator`:

- **All-or-Nothing Rule**: Every attribute key listed in `from_attributes` must exist on the span. If any listed key is missing, the span name is left unchanged.
- **Cardinality Control**: Useful when normalizing generic instrumentation names (for example, combining `http.request.method` and `http.route`) into low-cardinality operation names.

### 2.3 Extracting Attributes from Span Name (`name.to_attributes`)

Applies an ordered list of regular expressions (`rules`) containing Go-style named capture groups `(?P<name>...)` against the span name:

- Each matched capture group writes (or overwrites) the span attribute `name` with the captured substring.
- Unless `keep_original_name: true` is configured, each captured substring in the span name is replaced in-place with the literal placeholder `{name}` to reduce span-name cardinality.
- **`break_after_match`** (default `false`): When `false`, all matching rules in the list run sequentially against the evolving span name; when `true`, processing stops after the first matching rule.
- **`keep_original_name`** (default `false`): Preserves the original span name while still extracting attributes.

### 2.4 Status Mutation (`status`)

Sets the span's canonical status:

- `code`: One of `Ok`, `Error`, or `Unset`.
- `description`: Optional human-readable status message (meaningful when `code: Error`).

## 3. Configuration Trade-Offs and Migration to OTTL

| Behavior                               | `spanprocessor` Behavior                             | Migration Check for `transformprocessor` (OTTL)                           |
| -------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------- |
| Missing attribute in `from_attributes` | Skips rename silently                                | Guard OTTL `Concat` with `where attributes["k"] != nil`                   |
| Multiple `to_attributes.rules`         | Sequential mutation unless `break_after_match: true` | Order OTTL `replace_pattern` and `extract_patterns` statements explicitly |
| Attribute overwrite                    | Overwrites existing attribute keys on capture        | Verify whether `set` should guard pre-existing keys                       |

## 4. Primary Sources

- [OpenTelemetry Collector Contrib: spanprocessor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/spanprocessor/README.md)
- [Go Package Reference: processor/spanprocessor](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/spanprocessor)
