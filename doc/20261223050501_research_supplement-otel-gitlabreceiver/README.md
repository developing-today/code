# Research Supplement: OpenTelemetry Collector Contrib -- `gitlabreceiver`

- **Track / Cells**: Track G (`G754-G756`)
- **Batch**: `21513-b569` (`code-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [OpenTelemetry Collector Contrib: `receiver/gitlabreceiver/README.md`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/gitlabreceiver/README.md)
  - [Go Package Documentation: `gitlabreceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/gitlabreceiver)

## 1. Role and Signal Model

`gitlabreceiver` is an OpenTelemetry Collector Contrib receiver that ingests GitLab webhook events for CI/CD pipelines and converts them into OpenTelemetry traces and spans. Internally, the receiver abstracts span creation across GitLab event types (`pipeline`, `stage`, and `job`) via its `GitlabEvent` model, emitting structured CI/CD execution traces with VCS metadata attributes (including experimental attributes such as `vcs.repository.visibility` and `vcs.repository.ref.default`).

## 2. Webhook Configuration and Hardening

The receiver exposes an HTTP webhook server with the following primary configuration options:

- **`path`** (default `/events`): HTTP path where GitLab webhook event payloads are posted.
- **`health_path`** (default `/health` or `/health_check` depending on receiver config defaults): Endpoint for liveness/health checks, exempt from `required_headers` enforcement.
- **`secret`** (optional): Shared secret used to validate incoming GitLab webhook payloads.
- **`required_headers`** (optional): Key-value map of required HTTP headers (stored via `configopaque.String`) that incoming requests must supply; fixed GitLab headers cannot be overwritten, while customizable headers can be configured.

**Security guidance**: Because the webhook endpoint accepts external HTTP POST traffic, deployments must secure it with a strong `secret` token and place it behind a Web Application Firewall (WAF) or equivalent ingress protection.

## 3. Known Tracing Limitations

1. **No manual job-level trace correlation**: Deterministic trace ID generation relies on the pipeline's `finished_at` timestamp, which is only known after the pipeline finishes. Running CI jobs therefore cannot compute the same trace ID in advance to attach manually instrumented spans to the receiver's auto-generated pipeline trace.
2. **Child and multi-project pipelines**: Parent/trigger relationships across child or multi-project pipelines are not yet linked into a single unified trace; each pipeline produces an independent trace.

## 4. Operational Takeaways for CI/CD Observability

- **Post-hoc pipeline visibility**: `gitlabreceiver` excels at zero-instrumentation, org-wide CI/CD duration and failure visibility across repositories via GitLab webhooks.
- **Complementary instrumentation**: Teams needing deep span-level correlation inside running build steps must either instrument jobs as standalone traces with shared CI metadata attributes (pipeline ID, job ID) or await upstream trace-context propagation support that does not depend on `finished_at`.
