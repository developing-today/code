# Research Supplement: OpenTelemetry Collector Contrib -- `podmanreceiver` (Podman Stats Receiver)

- **Batch / Track / Cells**: `21513-b438` / Track G / `G580-G582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - Go Packages Documentation, `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/podmanreceiver` (`https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/podmanreceiver`)

## 1. Role and Architecture

The OpenTelemetry `podmanreceiver` (configured under `receivers: podman_stats:`) polls the Podman service API on a fixed interval to collect CPU, memory, network, and block I/O telemetry for all running containers. Internally it uses the official `libpod` Go bindings via a `PodmanClient` interface.

## 2. Configuration, Rootless Sockets, and SSH Transport

Key configuration fields:

- `endpoint` (default `unix:///run/podman/podman.sock`): Address of the Podman service API.
  - **Rootful Podman**: Uses the system socket `unix:///run/podman/podman.sock` (requires elevated permissions).
  - **Rootless Podman** (default Podman mode): Must point to the user runtime socket `unix:///run/user/<UID>/podman/podman.sock` (or `unix://$XDG_RUNTIME_DIR/podman/podman.sock`).
  - **Remote SSH**: Supports `ssh://<user>@<host>:<port>/run/user/<UID>/podman/podman.sock` alongside `ssh_key` and `ssh_passphrase`.
- `collection_interval` (default `10s`): Polling cadence for container stats.
- `initial_delay` (default `1s`): Startup wait before first scrape.
- `timeout` (default `5s`): Maximum wait time per Podman API call.
- `api_version`: Optional override when targeting Podman API versions older than the tested `3.3.1+` baseline (for example, `3.2.0`).
- `metrics`: Per-metric enable/disable map (for example, disabling `container.cpu.usage.system`).

## 3. Emitted Metrics and Build Tags

Core emitted metrics:

- CPU: `container.cpu.usage` (and per-mode CPU metrics)
- Memory: `container.memory.usage.limit`, `container.memory.usage.total`, `container.memory.percent`
- Network: `container.network.io.usage.tx_bytes`, `container.network.io.usage.rx_bytes`
- Block I/O: `container.blockio.io_service_bytes_recursive.read`, `container.blockio.io_service_bytes_recursive.write`

**Build Tags**: Because `libpod` bindings pull in C/system dependencies for unused image/storage features, the receiver documentation recommends compiling custom collector distributions with `-tags containers_image_openpgp,exclude_graphdriver_btrfs,exclude_graphdriver_devicemapper` to strip unnecessary native dependencies without affecting stats collection.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.
