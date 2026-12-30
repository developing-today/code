# Research Supplement: OpenTelemetry Collector Contrib `chronyreceiver`

- **Track / Cells**: Track G (`G544-G546`)
- **Batch**: `21513-b411` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [Go Package Documentation: `opentelemetry-collector-contrib/receiver/chronyreceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/chronyreceiver)

## Overview

The `chronyreceiver` component in `opentelemetry-collector-contrib` collects time-synchronization metrics directly from a local or remote `chronyd` daemon, complementing generic network-probing `ntpreceiver` telemetry with local clock-discipline status from Chrony.

## Configuration Surface

- **Socket / Endpoint**: Connects to `chronyd` (e.g., via Unix domain socket `chronyd.sock` mounted under `file_mount_path: /run/chrony` or UDP command port).
- **`timeout`** (e.g., `10s`): Bounds how long the receiver waits for a `chronyd` status reply before failing the scrape cycle.
- **`collection_interval`**: Controls the periodic polling cadence at which clock-tracking metrics are gathered and emitted into the collector metrics pipeline.

## Operational and Specification Takeaways

1. **Local Daemon Socket Permissions**: When running the OpenTelemetry Collector in a container alongside host `chronyd`, bind-mounting `/run/chrony` (`file_mount_path`) with appropriate read/write socket permissions is required for Unix-socket communication.
2. **Complementary Time Observability**: Pairing `chronyreceiver` (host-level clock discipline and skew) with `ntpreceiver` (upstream NTP reference reachability) separates local OS clock-slew issues from network time-source drift.
