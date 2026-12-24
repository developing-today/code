# Research Supplement: OpenTelemetry Collector Contrib -- `webhookeventreceiver`

- **Batch / Track / Cells**: `21513-b465` / Track G (OpenTelemetry Collector Receivers) / `G616-G618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib `receiver/webhookeventreceiver` (Stability: `beta` for `logs`).
  - Package docs: <https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/webhookeventreceiver>
  - Contrib changelog: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md>

## 1. Component Role and Pipeline Integration

`webhookeventreceiver` exposes an HTTP endpoint that ingests generic webhook POST payloads as OpenTelemetry log records. It is designed to pair with downstream pipeline processors (such as `transformprocessor`) to parse, filter, and map arbitrary third-party webhook JSON or line-delimited payloads into structured telemetry.

## 2. Core Configuration Surface

- **HTTP Endpoints & Timeouts**:
  - `path` (default `/events`, must begin with `/`): endpoint accepting webhook payloads.
  - `health_path` (default `/health_check`): liveness/readiness endpoint.
  - `read_timeout` (default `500ms`) and `write_timeout` (default `500ms`).
  - `max_request_body_size` (inherits default from `confighttp`): rejects oversized payloads with an HTTP error.
- **Payload Splitting**:
  - `split_logs_at_newline` (default `false`): emits one log record per line in the request body.
  - `split_logs_at_json_boundary` (default `false`): parses the request body as JSON and emits each JSON object as an individual log record. Note: `split_logs_at_newline` overrides `split_logs_at_json_boundary`, so only one should be enabled at a time.
- **Header Extraction & Authentication**:
  - `required_header` (`key`, `value`): enforces presence and exact match of a static header (excluded when converting headers to attributes).
  - `convert_headers_to_attributes`: copies all request headers (except `required_header`) into log attributes.
  - `header_attribute_regex`: selectively copies headers matching a regex into log attributes prefixed with `header.`.
- **HMAC-SHA256 Signature Verification (`hmac_signature`)**:
  - Verifies webhook authenticity via HMAC-SHA256 hex digest (compatible with GitHub `X-Hub-Signature-256` with prefix `sha256=` and Fingerprint `fpjs-event-signature` with prefix `v1=`).
  - Fields: `secret`, `header`, and `prefix` (all required when `hmac_signature` is configured).
  - **FIPS 140-3 constraint**: When the collector runs under Go FIPS 140-3 mode (`GODEBUG=fips140=on` or `GODEBUG=fips140=only`), `hmac_signature.secret` must be at least **14 bytes**; shorter secrets are rejected at startup.

## 3. Specification and Design Takeaways for Spec-Gen

- **Mutually exclusive splitting flags**: Config validators should reject or warn when both `split_logs_at_newline` and `split_logs_at_json_boundary` are set `true`, since newline splitting silently takes precedence.
- **Cryptographic webhook hardening**: Prefer `hmac_signature` over static `required_header` tokens for internet-facing collectors, and validate secret length >= 14 bytes to remain FIPS 140-3 compliant.
- **Attribute hygiene**: Prefer `header_attribute_regex` over `convert_headers_to_attributes` to prevent leaking `Authorization` or proxy-injected credentials into log storage.

## 4. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm defaults (`/events`, `/health_check`, `500ms`), splitting precedence, header attribute prefix (`header.`), and FIPS 140-3 14-byte HMAC key rule against `webhookeventreceiver` docs.
- Confirm additive-only scope under `doc/20261220234503_research_supplement-otel-webhookeventreceiver/README.md`.
