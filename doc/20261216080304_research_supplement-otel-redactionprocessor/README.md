# OpenTelemetry Collector `redactionprocessor`: Fail-Closed Attribute Filtering and Value Masking

- **Batch**: `21513-b242` (`code-producer-seat`)
- **Track / Cells**: Track G (`G319`-`G321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Execution Model and Fail-Closed Default

The OpenTelemetry Collector Contrib `redactionprocessor` sanitizes span, log, and metric datapoint attributes before telemetry leaves the collector. Its key-filtering behavior is **fail-closed by default**:

- `allow_all_keys: false` (default): Only attributes explicitly listed in `allowed_keys` are retained. If `allowed_keys` is empty, **all** attributes are deleted before any value regexes run.
- `allow_all_keys: true`: Disables the `allowed_keys` allowlist while still enforcing `blocked_values` and `blocked_key_patterns`.

## 2. Evaluation Order and Precedence Rules

```yaml
processors:
  redaction:
    allow_all_keys: false
    ignored_keys:
      - sampling.threshold
      - sampling.randomness
    allowed_keys:
      - description
      - group
      - id
      - name
    blocked_key_patterns:
      - ".*token.*"
      - ".*api_key.*"
    blocked_values:
      - "4[0-9]{12}(?:[0-9]{3})?"
      - "mycompany.com"
    allowed_values:
      - "support.mycompany.com"
    summary: debug
```

1. **Ignored keys first (`ignored_keys` / `ignored_key_patterns`)**: Matching attributes pass through untouched and bypass both key deletion and value masking. Use strictly for known-safe operational metadata.
2. **Key allowlist (`allowed_keys` unless `allow_all_keys: true`)**: Attributes not on the allowlist are deleted outright (never reaching `blocked_values` inspection).
3. **Value masking (`blocked_values` vs. `allowed_values`) and `blocked_key_patterns`**: Applied to retained keys. `allowed_values` takes precedence over `blocked_values`, enabling operators to carve out known-safe strings (such as `support.mycompany.com`) while masking a broader pattern (`mycompany.com`).

## 3. Audit Telemetry (`summary: debug`)

Setting `summary: debug` attaches diagnostic audit attributes to each processed item:

- `redaction.allowed.keys` / `redaction.allowed.count`: Keys that passed through or were preserved via `allowed_values`.
- `redaction.masked.keys` / `redaction.masked.count`: Keys whose values were masked.
- `redaction.redacted.keys`: Keys deleted by the allowlist.
- `redaction.ignored.count`: Count of ignored keys (ignored key names themselves are not enumerated).

## 4. Pipeline Interaction Pitfall: Probabilistic Samplers

When `redactionprocessor` runs downstream of `probabilistic_sampler` (which appends `sampling.threshold` and `sampling.randomness` attributes to logs/spans):

- Under `allow_all_keys: false`, omitting those two keys from `ignored_keys` deletes them silently.
- Even if added to `allowed_keys`, a broad hex-string pattern in `blocked_values` (e.g., `[0-9a-f]{12,}`) will mask `sampling.randomness` to `****`.
- **Fix**: Place both `sampling.threshold` and `sampling.randomness` in `ignored_keys` so they survive both allowlist filtering and value-regex masking.

## 5. Sources

- OpenTelemetry Collector Contrib -- `redactionprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/redactionprocessor/README.md
- OneUptime (Dec 2026) -- Preserving OTel Probabilistic Log Sampler Threshold Attributes: https://oneuptime.com/blog/post/2026-12-04-preserve-otel-probabilistic-log-sampler-threshold-attributes/view
