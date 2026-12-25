# Research Supplement: OpenTelemetry Collector `healthcheckextension` and `healthcheckv2extension`

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b287` / `offset-producer-seat` / Track G (`G379`-`G381`)
- **Primary Sources**:
  - [Health Check Extension - opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/healthcheckextension/README.md)
  - [Health Check Extension V2 - opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/healthcheckv2extension/README.md)

## 1. Legacy `healthcheckextension` Configuration and Caveats

`healthcheckextension` exposes an HTTP endpoint suitable for Kubernetes liveness and readiness probes:

- **`endpoint`** (default `localhost:13133`): HTTP server bind address (supports full `ServerConfig`, including TLS `cert_file`, `key_file`, and `client_ca_file`).
- **`path`** (default `"/"`): HTTP path serving the probe response.
- **`response_body`**: Optional static overrides (`response_body.healthy` and `response_body.unhealthy`) replacing the default response payload.
- **Legacy Status Mapping**: Under the default compatibility implementation, collector lifecycle `Ready()` transitions return `200 OK` and `NotReady()` returns `503 Service Unavailable`.
- **Deprecated `check_collector_pipeline` Warning**: The `check_collector_pipeline` setting (`enabled`, `interval`, `exporter_failure_threshold`) is explicitly documented as broken/deprecated (tracked in `opentelemetry-collector-contrib#11780`) and should not be enabled in production.

## 2. Migration to Component Status Reporting (`healthcheckv2extension`)

OpenTelemetry Collector is migrating health checks from coarse lifecycle hooks to event-driven **Component Status Reporting** (`StatusEvent` aggregation):

- **Feature Gate on `healthcheckextension`**: Passing `--feature-gates=+extension.healthcheck.useComponentStatus` (default `false`) switches `healthcheckextension` to the shared v2 status-event aggregator while retaining existing configuration structure. Under the feature gate, `Ready()`/`NotReady()` manage pipeline lifecycle only while health outcomes derive from component `StatusEvent` streams.
- **Dedicated `healthcheckv2extension` Capabilities**:
  - Supports **HTTP** and **gRPC** (`HealthCheckRequest { string service = 1; }`, using `""` for overall collector health) health services independently or together.
  - Default HTTP status endpoint is `/status` (configurable via `http.status.path`).
  - Supports JSON detail inspection via `?verbose` and per-pipeline scoping via `?pipeline=<name>` (for example, `/status?pipeline=traces/http&verbose`).
  - **Probe Error-Mapping Caution**: By default, component error statuses appear in the JSON body without flipping the HTTP/gRPC status code to unhealthy; operators must opt in explicitly to fail probes on recoverable or permanent errors. Because a permanent error requires human intervention and a container restart will not resolve it, failing Kubernetes liveness probes on permanent errors can cause unproductive restart loops.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify both `opentelemetry-collector-contrib` README URLs resolve and match the settings and feature-gate names documented above.
