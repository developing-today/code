# Research Supplement: OpenTelemetry Collector `zpagesextension`

- **Batch**: `21513-b350` (`code-producer-seat`)
- **Track / Cells**: Track G (`G463`-`G465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Core, _zPages Extension (`zpagesextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector/tree/main/extension/zpagesextension

## 1. Architecture, Default Binding, and Diagnostic Endpoints (G463)

The core OpenTelemetry Collector `zpagesextension` embeds an in-process HTTP diagnostic UI inspired by Google's zPages, enabling live inspection of Collector pipelines, feature gates, extensions, and sampled internal trace spans without external observability infrastructure.

- **Default Listener**: `endpoint: localhost:55679` (loopback-only by default for security; configurable via standard `confighttp.ServerConfig` fields including `tls`).
- **Activation**: Must be declared under `extensions.zpages` AND enabled in `service.extensions: [zpages]`.
- **Standard Diagnostic Paths**:
  - `/debug/servicez`: Displays Collector build metadata (command, version, git hash, start time, uptime) and links to other zPages.
  - `/debug/pipelinez`: Lists every active `traces`, `metrics`, and `logs` pipeline with its wired receivers, processors (in execution order), exporters, and connectors, plus live mutability/capabilities metadata.
  - `/debug/extensionz`: Lists all loaded and active Collector extensions.
  - `/debug/featurez`: Displays every registered Collector feature gate, its lifecycle stage (`alpha`, `beta`, `stable`, `deprecated`), description, and whether it is currently enabled or disabled.
  - `/debug/tracez`: Latency-bucketed table of sampled internal Collector spans (running, latency buckets, and error samples) for diagnosing slow exporters or stalled processors.

## 2. Configuration Surface and `expvar` Option (G464)

Key configuration fields in `zpagesextension`:

- **`endpoint`** (`string`, default `"localhost:55679"`): Listen address and port.
- **`expvar.enabled`** (`bool`, default `false`): When `true`, mounts Go's `/debug/vars` (`expvar`) JSON endpoint alongside `/debug/*z`, exposing process memory stats (`memstats`), command line, and custom exported counters.
- **Standard HTTP Server Controls**: Supports `tls` (mTLS client cert verification recommended if bound beyond loopback), `auth`, `cors`, and `include_metadata`.

## 3. Security Posture and Spec-Gen Invariants (G465)

- **Sensitive Metadata Exposure**: `/debug/pipelinez`, `/debug/tracez`, and `/debug/vars` reveal internal topology, feature flags, and sampled span attributes/errors. Production deployments keep `endpoint` bound strictly to `localhost:55679` (accessed via `kubectl port-forward` or authenticated sidecar proxy) and leave `expvar.enabled: false` unless explicitly required.
- **Zero Pipeline Data-Path Dependency**: `zpagesextension` runs as an extension (`component.KindExtension`) outside the telemetry data pipeline, so pipeline backpressure or exporter outages do not prevent operators from inspecting `/debug/tracez` and `/debug/pipelinez`.
- **Config & Runtime Test Targets**:
  1. Verify default configuration binds to `localhost:55679` and serves HTTP `200` on `/debug/servicez`, `/debug/pipelinez`, `/debug/extensionz`, `/debug/featurez`, and `/debug/tracez`.
  2. Verify `/debug/vars` returns `404` when `expvar.enabled` is `false` (default) and returns `200` JSON when `expvar.enabled: true`.
  3. Verify `zpages` declared in `extensions:` without `service.extensions: [zpages]` does not open port `55679`.
  4. Verify invalid `endpoint` syntax fails Collector config validation at startup.
- **Primary Source**: OpenTelemetry Collector Core, *zPages Extension (`zpagesextension`)* -- https://github.com/open-telemetry/opentelemetry-collector/tree/main/extension/zpagesextension
