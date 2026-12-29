# Research Supplement: OpenTelemetry Collector Contrib -- `dockerstatsreceiver` (Docker Stats Receiver)

- **Batch / Track / Cells**: `21513-b440` / Track G / `G583-G585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - Go Packages Documentation, `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/dockerstatsreceiver` (`https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/dockerstatsreceiver`)

## 1. Role and Configuration

The OpenTelemetry `dockerstatsreceiver` (configured under `receivers: docker_stats:`, alpha metrics stability) queries the local Docker daemon container stats API on a configurable cadence (`collection_interval`, default `10s`) to emit CPU, memory, network, and block I/O metrics for running containers.

Key configuration options:

- `endpoint`: Defaults to `unix:///var/run/docker.sock` on Linux and `npipe:////./pipe/docker_engine` on Windows.
- `api_version`: Automatically negotiates the highest mutually supported Docker daemon API version when omitted; when pinned, must be specified as a quoted string (e.g., `"1.44"` rather than float `1.44`).
- `excluded_images`: Supports literal names, globs (`*[]{}?`), and slash-delimited regexes (`/regex/`), plus `!`-prefixed negations (such as `!/regex/` or `!my*container`) to exclude everything except matching containers.
- `metrics`: Per-metric enable/disable map for opting in or out of optional telemetry.

## 2. Security Isolation for Docker Socket Access

Accessing `/var/run/docker.sock` requires root or membership in the host `docker` group (e.g., via `--group-add` when running the collector in a container). Because Docker socket access is effectively root-equivalent on the host, the receiver documentation recommends running `docker_stats` in a dedicated, isolated collector instance that exposes **no inbound receiver ports** (such as OTLP or Zipkin) and only exports metrics via OTLP to a primary collector, minimizing RCE attack surface.

## 3. Metric Schema Evolution Notes

- **CPU Utilization**: Migrated from deprecated `container.cpu.percent` to OpenTelemetry-aligned `container.cpu.utilization` (old metric removed in v0.89.0+).
- **Memory & Block I/O**: Memory metrics in bytes use non-monotonic sums rather than gauges, and block I/O metrics carry `operation` attributes (e.g., `operation:read`).

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.
