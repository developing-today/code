# OpenTelemetry Collector `redactionprocessor` Attribute Filtering and Masking

- **Track / Cells**: Track G (`G253`, `G254`, `G255`)
- **Batch**: `21513-b193` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Fail-Closed Filtering Order

The OpenTelemetry Collector Contrib `redactionprocessor` sanitizes span, log, and metric datapoint attributes before telemetry leaves the collector pipeline. Evaluation follows a strict precedence order:

1. **Bypass (`ignored_keys` / `ignored_key_patterns`)**: Matching attributes pass through immediately without deletion or value masking. Reserve these strictly for attributes guaranteed to be non-sensitive.
2. **Allowlist (`allowed_keys` vs `allow_all_keys`)**: By default (`allow_all_keys: false`), the processor is **fail-closed**: if `allowed_keys` is empty, every non-ignored attribute is deleted before any value regex runs. Set `allow_all_keys: true` only when you want pure blocklist masking without dropping unknown keys.
3. **Key-pattern masking (`blocked_key_patterns`)**: Retained attributes whose keys match configured RE2 regular expressions (for example `.*token.*` or `.*api_key.*`) have their values masked.
4. **Value-pattern masking (`blocked_values` vs `allowed_values`)**: Retained attribute values are tested against RE2 regexes in `blocked_values` in list order, replacing matched substrings with `****` (or a configured hash). Crucially, **`allowed_values` takes precedence over `blocked_values`**, allowing operators to whitelist safe values (such as `support.mycompany.com`) while blocking broader patterns (`mycompany.com`).

## 2. Hashing Modes and Audit Summaries

- **Deterministic hashing (`hash_function`)**: Instead of static `****` masking, operators can hash matched substrings to preserve correlation across traces or logs. Supported functions include `md5`, `sha1`, `sha3` (SHA3-256), `hmac-sha256` (requiring a 32+ byte `hmac_key`), and `hmac-sha512` (requiring a 64+ byte `hmac_key`). Note that `md5` and `sha1` are not FIPS 140-3 approved.
- **Audit telemetry (`summary`)**: Setting `summary: debug` attaches audit attributes naming redacted, masked, and `allowed_values`-kept keys per telemetry item (while `ignored_keys` are only counted in `redaction.ignored.count` and span-name mutations are not listed).

## 3. Performance Considerations

- **RE2 engine constraints**: Patterns use Go's linear-time RE2 syntax (no lookarounds or backreferences). To limit collector CPU overhead under high log/span throughput, minimize regex count, keep expressions simple, and prefer `blocked_key_patterns` over scanning every attribute value whenever sensitive fields have predictable key names.

## 4. Primary Sources

- OpenTelemetry Collector Contrib `redactionprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/redactionprocessor/README.md
- Grafana Alloy `otelcol.processor.redaction` Reference: https://grafana.com/docs/alloy/latest/reference/components/otelcol/otelcol.processor.redaction/
