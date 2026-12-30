# OpenTelemetry Collector Contrib: Generic Webhook Event Receiver (`webhookeventreceiver`)

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track G (`G793-G795`)
- **Batch**: `21513-b600` (`offset-producer-seat`)

## 1. Component Overview

The OpenTelemetry Collector Contrib `webhookeventreceiver` (canonical component type `webhook_event`; deprecated alias `webhookevent` still accepted with a deprecation warning; stability: `beta` for `logs`) ingests generic HTTP webhook payloads and emits them as OpenTelemetry log records for downstream processing (for example, via the `transform` processor).

## 2. Configuration Surface & Behavioral Invariants

1. **HTTP Server & Routing**:
   - Inherits standard `confighttp` server settings (`endpoint`, `max_request_body_size`, TLS, auth). Requests exceeding `max_request_body_size` are rejected with an error.
   - `path` (default: `/events`): Target HTTP path for webhook ingestion; must begin with a leading `/`.
   - `health_path` (default: `/health_check`): Endpoint exposed for liveness/readiness checks.
   - `read_timeout` (default: `500ms`) and `write_timeout` (default: `500ms`): Per-request I/O deadlines.
2. **Payload Splitting Semantics**:
   - `split_logs_at_newline` (default: `false`): Emits one log record per line in the HTTP request body.
   - `split_logs_at_json_boundary` (default: `false`): Parses the request body as JSON and emits one log record per JSON object.
   - Precedence invariant: `split_logs_at_newline` overrides `split_logs_at_json_boundary`; only one splitting mode should be enabled at a time.
3. **Header Extraction & Authentication**:
   - `required_header` (`key`, `value`): Enforces a static shared-header check on incoming requests; excluded when `convert_headers_to_attributes` is enabled so secrets are not leaked into log attributes.
   - `convert_headers_to_attributes` and `header_attribute_regex`: Promote request headers to log attributes (regex-matched headers are prefixed with `header.`).
   - `hmac_signature` (`secret`, `header`, `prefix`): Verifies HMAC-SHA256 hex digest signatures (compatible with GitHub `X-Hub-Signature-256` / `sha256=` and Fingerprint `fpjs-event-signature` / `v1=`).
   - FIPS 140-3 constraint: Under `GODEBUG=fips140=on` or `GODEBUG=fips140=only`, `hmac_signature.secret` must be at least 14 bytes or collector startup fails.

## 3. Primary References

- OpenTelemetry Collector Contrib `webhookeventreceiver` Go package docs: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/webhookeventreceiver
- OpenTelemetry Collector Contrib Changelog: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md
