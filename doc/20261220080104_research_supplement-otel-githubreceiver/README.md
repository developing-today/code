# Research Supplement: OpenTelemetry Collector Contrib -- GitHub Receiver (`githubreceiver`)

- **Batch / Track**: `21513-b449` / Track G (`G595-G597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Go package docs: `https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/githubreceiver`
  - Source `config.go`: `https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/githubreceiver/config.go`
  - Security advisory context (`CVE-2026-55701`): `https://www.ox.security/ox-radar/cve/CVE-2026-55701/`

## 1. Dual Ingestion Architecture

`githubreceiver` collects GitHub telemetry through two distinct mechanisms:

1. **VCS Metrics Scraping**: Polls GitHub GraphQL and REST APIs for repository and organization metrics (default concurrency `50` to stay under GitHub's 100-concurrent-request limit; `merged_pr_lookback_days` defaults to `30`).
2. **GitHub Actions Webhook Traces**: Exposes an HTTP webhook endpoint (default path `/events`, health endpoint `/health_check`) that converts GitHub Actions `workflow_run` and `workflow_job` events into OpenTelemetry traces.

## 2. Deterministic Trace/Span IDs and Attribute Enrichment

- **Deterministic IDs**: Trace IDs and root Span IDs are derived deterministically from `${{ github.run_id }}` and `${{ github.run_attempt }}`, allowing individual workflow steps (via `otel-cli` or similar) to emit child spans that correlate cleanly with receiver-generated workflow traces.
- **`service.name` Precedence**:
  1. Explicit `service_name` in `WebHook` config
  2. `service_name` key in repository Custom Properties
  3. Derived from repository name
  4. Fallback `unknown_service` per OpenTelemetry semantic conventions
- **Span Events & Custom Properties**: Setting `include_span_events: true` attaches the raw webhook JSON (typically 5-50 KB) as a span event (`github.workflow_run.event` / `github.workflow_job.event` under `event.payload`). Repository custom properties are exported as `github.repository.custom_properties.*` resource attributes normalized to `snake_case`.

## 3. Configuration Guardrails and Security (`CVE-2026-55701`)

- **Reserved Headers**: `config.go` rejects configuring `required_headers` for GitHub's built-in headers (`X-GitHub-Event`, `X-GitHub-Delivery`, `X-GitHub-Hook-ID`, `X-Hub-Signature-256`) and enforces `read_timeout <= 10s`.
- **Webhook Authentication (`CVE-2026-55701`, fixed in v0.151.0)**: Prior to v0.151.0, `required_headers` were parsed in `config.go` but not enforced in request handling; when `secret` was also empty, HMAC validation was skipped, allowing unauthenticated trace injection. Production deployments must run `>= v0.151.0`, set a non-empty webhook `secret` for `X-Hub-Signature-256` HMAC verification, and restrict ingress to GitHub webhook IP ranges.
