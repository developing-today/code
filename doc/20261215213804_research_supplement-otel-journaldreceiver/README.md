# OpenTelemetry Collector `journaldreceiver`

- **Batch**: `21513-b224` (`offset-producer-seat`, Track G `G295`-`G297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Journald Receiver README_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/journaldreceiver/README.md`)

## 1. Execution Model (`journalctl` Subprocess)

`journaldreceiver` ingests structured Linux systemd journal logs into OpenTelemetry Collector log pipelines by spawning and streaming from the host or container `journalctl` binary (JSON output mode). Because it shells out to `journalctl`, the collector image or host environment MUST include a compatible `journalctl` binary and read permissions on the target journal files (typically membership in the `systemd-journal` group or appropriate container security context).

## 2. Core Filtering and Boolean Composition

`journaldreceiver` exposes high-level filter fields that translate directly into `journalctl` flags and match expressions:

- **`directory`**: Points `journalctl -D <path>` at a mounted journal directory (such as `/var/log/journal` or `/run/log/journal` inside a Kubernetes DaemonSet pod).
- **`units`**: List of systemd unit names (e.g., `containerd`, `kubelet`).
- **`priority`**: Syslog severity threshold (e.g., `info`, `warning`, `err`).
- **`dmesg`**: Restricts output to kernel messages (`--dmesg`).
- **`matches`**: Arbitrary `FIELD=VALUE` journald match expressions.

**Filter Precedence**: Top-level filters combine with logical `AND` across categories and logical `OR` within `units`:

`(dmesg) AND (priority) AND (units[0] OR units[1] OR ...)`

## 3. Checkpointing and Restart Behavior

- **`start_at`**: Controls whether initial collection starts at `end` (default, tailing new entries only) or `beginning` (replaying historical journal entries).
- **`storage`**: Attaches a `file_storage` extension to persist the systemd journal cursor across collector restarts, preventing duplicate ingestion or missed logs during DaemonSet rollouts.

## 4. Kubernetes DaemonSet Troubleshooting & Hardening

1. **Validate mounted journal access directly**: Verify inside the collector pod with `kubectl exec -it <pod> -- journalctl -D /var/log/journal -n 5` to catch binary/ABI or journal-format mismatches between host `systemd` and container `journalctl`.
2. **Pin container `systemd`/`journalctl` version**: Keep the collector container's `journalctl` version at least as new as the host's `systemd-journald` to avoid unreadable compressed journal frames or crashes.
3. **Always pair `storage` with `start_at: end`**: Without persistent cursor storage, every pod restart drops logs emitted during the restart window (with `start_at: end`) or replays the entire host journal (with `start_at: beginning`).

- **Primary Source**: OpenTelemetry Collector Contrib, _Journald Receiver README_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/journaldreceiver/README.md`)
