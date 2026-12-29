# OpenTelemetry Collector `journaldreceiver`: `journalctl` Filtering and Containerized Collection

- **Batch**: `21513-b296` (`Track G`, cells `G391`-`G393`)
- **Primary Sources**:
  - [Journald receiver README -- opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/journaldreceiver/README.md)
  - [Journald receiver container & Kubernetes examples](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/journaldreceiver/examples/container/README.md)

## 1. `journalctl` Subprocess Model & Filtering (G391)

`journaldreceiver` ingests Linux systemd journal logs by shelling out to the `journalctl` binary and translating receiver configuration into `journalctl` arguments:

- **Unit, identifier, and priority filtering**: Parameters such as `units` (e.g., `kubelet`, `systemd`), `identifiers` (e.g., `systemd`), and `priority` (e.g., `info`) are passed directly to `journalctl`, filtering entries at the source before they enter the collector pipeline.

## 2. Container & Kubernetes DaemonSet Deployment (G392)

Because `journaldreceiver` invokes `journalctl`, containerized collectors require both the `journalctl` binary inside the container image and read-only access to the host's journal directory:

- **Read-only bind mount**: Mount the host's `/var/log/journal` directory read-only into the collector container (e.g., `--mount type=bind,source=/var/log/journal,target=/opt/journal,ro`) and point the receiver's `directory` setting at the mounted path.
- **Kubernetes DaemonSet pattern**: Deploy the collector as a `DaemonSet` with a `ConfigMap` supplying `otel-config` and a hostPath read-only volume for `/var/log/journal` so each node's `kubelet` and `systemd` logs are collected locally.

## 3. Compatibility & Engineering Takeaways (G393)

- **Binary compatibility**: Verify that the `journalctl` version bundled in the collector container image is compatible with the host's systemd journal file format (especially when host systemd enables newer compression features such as zstd).
- **Engineering takeaways for `developing-today/code`**:
  - Always mount `/var/log/journal` read-only (`ro`) and verify `journalctl --version` in CI image checks before rolling out containerized `journaldreceiver` DaemonSets.
  - Scope `units` and `priority` filters explicitly to avoid ingesting noisy debug journal floods into downstream log pipelines.

Refs #21513
Refs #18437
Refs #20785
