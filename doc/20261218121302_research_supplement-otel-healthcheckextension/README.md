# Research Supplement: OpenTelemetry Collector `healthcheckextension`

- **Batch**: `21513-b346` (`code-producer-seat`)
- **Track / Cells**: Track G (`G457`-`G459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Health Check Extension (`healthcheckextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/extension/healthcheckextension

## 1. Architecture, Default Endpoint, and Lifecycle States (G457)

The OpenTelemetry Collector `healthcheckextension` exposes an HTTP endpoint reporting the Collector's readiness and liveness status to orchestrators (Kubernetes probes, load balancers, service meshes).

- **Default Listener**: `endpoint: 0.0.0.0:13133` (or `localhost:13133` in hardened configs) serving HTTP `GET` on `path: "/"` (configurable).
- **Lifecycle State Machine**:
  - **Starting (`Start` called, before `Ready`)**: Returns HTTP `503 Service Unavailable` (`{"status":"Server not available",...}`) so traffic is withheld until all receivers, processors, and exporters initialize.
  - **Ready (`Ready()` hook invoked by Collector service)**: Transitions to HTTP `200 OK` (`{"status":"Server available","upSince":"<RFC3339>","uptime":"<duration>"}`).
  - **Shutting Down (`NotReady()` / `Shutdown()` called)**: Transitions back to HTTP `503 Service Unavailable` prior to tearing down receivers, allowing load balancers to drain in-flight telemetry cleanly.
- **Activation Requirement**: Declaring `health_check:` under top-level `extensions:` is insufficient; it must also be listed in `service.extensions: [health_check]` for the Collector to start and wire it.

## 2. Configuration Schema, Pipeline Health Checks, and TLS (G458)

Key configuration fields in `healthcheckextension`:

- **`endpoint` & `tls`**: Inherits standard `confighttp.ServerConfig` settings (`endpoint`, `tls.cert_file`, `tls.key_file`, `tls.client_ca_file`, `cors`, `auth`, `max_request_body_size`).
- **`path`**: URL path for the health probe (default `/`).
- **`response_body`**: Optional custom static response payloads:
  - `healthy`: Custom body returned when the Collector is healthy (`200 OK`).
  - `unhealthy`: Custom body returned when the Collector is unhealthy (`503 Service Unavailable`).
- **`check_collector_pipeline`**: Optional active pipeline saturation monitor with three parameters:
  - `enabled` (`bool`, default `false`): Enables tracking exporter failure rates across configured pipelines.
  - `interval` (`string`, default `"5m"`): Sliding time window over which exporter failure percentage is evaluated.
  - `exporter_failure_threshold` (`int`, default `5`): Maximum allowed failure count/threshold before the extension flips health status to `503 Service Unavailable`.

## 3. Operational Interactions and Spec-Gen Invariants (G459)

- **Kubernetes Probe Separation**: Using `healthcheckextension` for both `readinessProbe` and `livenessProbe` requires care when `check_collector_pipeline.enabled: true`: a downstream backend outage can trip `exporter_failure_threshold` and mark the extension `503`, which should remove the pod from readiness rather than causing a CrashLoopBackOff via liveness restarts.
- **Network Exposure**: Binding `endpoint` to `0.0.0.0:13133` vs. `127.0.0.1:13133` affects whether external kubelet HTTP probes can reach the container port; container networks require binding to the pod interface (or `0.0.0.0:13133`) with NetworkPolicy restricting access to the health port.
- **Config & Runtime Test Targets**:
  1. Verify extension returns `503` before `Ready()`, `200` after `Ready()`, and `503` after `NotReady()`.
  2. Verify custom `path` (e.g., `/healthz`) serves status while `/` returns `404`.
  3. Verify `response_body.healthy` and `response_body.unhealthy` override the default JSON payload verbatim.
  4. Verify `service.extensions` omission leaves the port unbound even when `extensions.health_check` is defined.
