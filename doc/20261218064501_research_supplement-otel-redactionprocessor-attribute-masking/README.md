# OpenTelemetry Collector `redactionprocessor` -- Attribute Filtering and Masking

- **Track / Cells**: Track G (`G442`, `G443`, `G444`)
- **Batch**: `21513-b335` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/redactionprocessor/README.md

## 1. Fail-Closed Filtering Pipeline

`redactionprocessor` removes span, log, and metric datapoint attributes that are not explicitly permitted and masks values matching sensitive patterns.

- **Key allowlist (`allowed_keys` / `allow_all_keys`)**: Designed to fail closed. When `allow_all_keys: false` (the default) and `allowed_keys` is empty, all attributes are dropped before any value regexes execute. Setting `allow_all_keys: true` disables key removal while still running value-masking rules.
- **Pass-through exemptions (`ignored_keys` / `ignored_key_patterns`)**: Exact keys or regex-matched keys bypass redaction unmodified and are counted in `redaction.ignored.count` without listing key names in debug audit attributes.

## 2. Value Masking, Precedence, and Hashing

- **`blocked_key_patterns`**: Regex list targeting attribute keys whose values should be masked even when the key itself is allowed.
- **`blocked_values` and `allowed_values` precedence**: Regular expressions in `blocked_values` are evaluated in configuration order against retained attribute values. If a value also matches `allowed_values`, it is NOT masked -- enabling explicit allowlisting of known-safe values (such as `support.mycompany.com`) under a broader block rule (`mycompany.com`).
- **Deterministic hashing**: `hash_function` supports keyed HMAC modes (`hmac-sha256`, `hmac-sha512`) with `hmac_key` loaded from an environment variable so masked values remain correlatable without exposing plaintext.

## 3. Audit Summary Modes

- `summary: debug`: Attaches audit attributes listing keys that were redacted, masked, or preserved via `allowed_values` (excluding ignored keys and span name changes).
- `summary: silent`: Suppresses per-item audit attributes for lower telemetry overhead in production pipelines.
