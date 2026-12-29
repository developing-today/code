# Track G Supplement (G85-G87): OpenTelemetry Resource Semantic Conventions (Service & Deployment)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry & Diagnostics) -- `G85`, `G86`, `G87`
- **Created**: 2026-12-12T15:28:00Z

## 1. Scope & Motivation

OpenTelemetry separates **Resource** attributes (immutable metadata describing
the entity producing telemetry) from per-signal attributes on traces, metrics,
and logs. When services emit ad-hoc labels (`app`, `env`, `svc`, `pod_id`)
instead of OpenTelemetry Semantic Conventions, backends cannot correlate logs,
metrics, and traces for the same workload or distinguish replicas from distinct
services. Standardizing `service.*` and `deployment.environment.name` at the
SDK/Collector resource layer enables cross-signal correlation without cardinality
drift.

## 2. Core `service.*` Identity & Version Attributes (`G85`)

| Attribute                 | Stability / Requirement  | Semantics & Uniqueness Rule                                                                                                                                            |
| ------------------------- | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`service.name`**        | Stable / **Required**    | Logical name of the service; **MUST** be identical across all horizontally scaled instances. If omitted, SDKs fall back to `unknown_service:<process_executable_name>` |
| **`service.namespace`**   | Experimental/Recommended | Logical grouping of services forming one application/system (e.g., `blog-site` containing `http-server` and `db`)                                                      |
| **`service.instance.id`** | Recommended              | Distinct identifier for a specific running replica/container (e.g., pod name or UUID) unique within `(service.namespace, service.name)`                                |
| **`service.version`**     | Stable / Recommended     | Release version or commit SHA (`2.0.0`, `a01dbef8a`) used to correlate latency/error regressions with deployments                                                      |

## 3. `deployment.environment.name` & Identity Boundaries (`G86`)

- **Key Name**: Use `deployment.environment.name` (replacing the deprecated
  `deployment.environment` key) with well-known values such as `production` or
  `staging` when applicable.
- **Uniqueness Subtlety**: Per the OpenTelemetry Deployment Resource spec,
  `deployment.environment.name` does **not** alter the uniqueness constraints
  defined by `(service.namespace, service.name, service.instance.id)`.
  Telemetry backends MUST treat `service.name=frontend` in `production` and
  `service.name=frontend` in `staging` as identifying the same logical service
  unless separated by `service.namespace` or filtered explicitly on
  `deployment.environment.name`.
- **Alerting & Dashboard Hygiene**: Always group SLOs and alert rules by both
  `service.name` and `deployment.environment.name` (or isolate environments via
  distinct `service.namespace` / Collector pipelines) so staging failures do not
  page production on-call.

## 4. SDK & Collector Configuration Checklist (`G87`)

- **Set `OTEL_SERVICE_NAME` & `OTEL_RESOURCE_ATTRIBUTES` Consistently**:
  Inject `service.name`, `service.version`, `service.instance.id`, and
  `deployment.environment.name` from deployment manifests (e.g., Kubernetes
  Downward API) rather than hardcoding them in application code.
- **Eliminate `unknown_service:*`**: Alert on any incoming telemetry matching
  `service.name =~ "unknown_service:.*"` to catch unconfigured SDK deployments
  early.
- **Keep High-Cardinality IDs on Resource, Not Metric Labels**: Keep
  `service.instance.id` bounded to active replica count and avoid leaking
  per-request IDs into Resource attributes.

## 5. Primary References

- OpenTelemetry Semantic Conventions -- Service Resource Attributes:
  https://opentelemetry.io/docs/specs/semconv/resource/service/
- OpenTelemetry Semantic Conventions -- Deployment Resource Attributes (`deployment.environment.name`):
  https://opentelemetry.io/docs/specs/semconv/resource/deployment-environment/
  | Attribute | Stability / Requirement | Semantics & Uniqueness Rule |
  | --- | --- | --- |
  | **`service.name`** | Stable / **Required** | Logical name of the service; **MUST** be identical across all horizontally scaled instances. If omitted, SDKs fall back to `unknown_service:<process_executable_name>` |
  | **`service.namespace`** | Experimental/Recommended | Logical grouping of services forming one application/system (e.g., `blog-site` containing `http-server` and `db`) |
  | **`service.instance.id`** | Recommended | Distinct identifier for a specific running replica/container (e.g., pod name or UUID) unique within `(service.namespace, service.name)` |
  | **`service.version`** | Stable / Recommended | Release version or commit SHA (`2.0.0`, `a01dbef8a`) used to correlate latency/error regressions with deployments |
