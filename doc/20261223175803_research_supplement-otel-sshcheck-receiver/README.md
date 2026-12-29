# OpenTelemetry Collector Contrib: `sshcheckreceiver`

- **Track / Cells**: Track G (`G787-G789`)
- **Batch**: `21513-b594` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [OpenTelemetry Collector Contrib -- sshcheckreceiver](https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/sshcheckreceiver)

## 1. Purpose and Role

`sshcheckreceiver` is an active synthetic-probing metrics receiver in `opentelemetry-collector-contrib`. On each scrape interval, it initiates an SSH connection (and optionally an SFTP session) to a configured remote endpoint, measuring handshake/session establishment latency and recording success or failure status metrics for infrastructure and bastion monitoring.

## 2. Configuration Surface

Key configuration parameters exposed by `sshcheckreceiver`:

- `endpoint` (required): Target `host:port` (for example, `bastion.internal:22`).
- `username`: SSH login username used during authentication.
- `password`: Optional password secret (managed via Collector config providers / environment variables, never hardcoded in plaintext).
- `key_file`: Path to an SSH private key file for public-key authentication.
- `known_hosts`: Path to an OpenSSH `known_hosts` file used to verify the remote server's host key.
- `ignore_host_key`: Boolean (default `false`); disables host-key verification when `true` (discouraged in production environments because it permits MITM spoofing).
- `check_sftp`: Boolean; when `true`, opens an SFTP subsystem client over the established SSH connection to verify SFTP availability end-to-end.
- `collection_interval` and `timeout`: Standard scraper-controller cadence and per-probe connection timeout.

### Authentication Modes

1. **Key-based authentication** (`key_file`): Preferred for automated synthetic probes using a dedicated low-privilege monitoring principal with restricted shell/command permissions.
2. **Password authentication** (`password`): Supported for legacy targets where key distribution is unavailable.
3. **Unauthenticated banner/handshake check**: If credentials are omitted or fail after transport negotiation, error classification distinguishes transport reachability from authentication failure.

## 3. Emitted Metrics and Attributes

`sshcheckreceiver` emits gauge metrics via the OpenTelemetry scraper framework:

| Metric                   | Type           | Unit | Description                                                            |
| :----------------------- | :------------- | :--- | :--------------------------------------------------------------------- |
| `sshcheck.duration`      | Gauge (double) | `ms` | Elapsed time to complete the SSH (and optional SFTP) check             |
| `sshcheck.status`        | Gauge (int64)  | `1`  | Binary check outcome (`1` for success, `0` for failure)                |
| `sshcheck.sftp_duration` | Gauge (double) | `ms` | Optional SFTP subsystem handshake latency when `check_sftp` is enabled |
| `sshcheck.sftp_status`   | Gauge (int64)  | `1`  | Binary SFTP check outcome (`1` for success, `0` for failure)           |

Key resource and metric attributes:

- `sshcheck.endpoint`: Target endpoint string (`host:port`).
- `sshcheck.error`: Error classification attribute attached on failed probes (e.g., connection refused, timeout, host key mismatch, authentication failure) to enable targeted alerting without high-cardinality raw error strings.

## 4. Operational Best Practices

- **Strict host-key verification**: Mount a managed `known_hosts` file and keep `ignore_host_key: false` so unexpected host-key rotation or MITM interception triggers an immediate `sshcheck.status == 0` alert.
- **Least-privilege probe accounts**: Restrict the probe account on target hosts (for example, `ForceCommand /bin/true` or `internal-sftp` with chroot) and disable agent/port forwarding (`AllowTcpForwarding no`, `X11Forwarding no`).
- **Scrape budget and timeout tuning**: Keep `timeout` strictly below `collection_interval` so slow or black-holed endpoints do not overlap across scrape ticks.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary repository URL resolves (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/sshcheckreceiver`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
