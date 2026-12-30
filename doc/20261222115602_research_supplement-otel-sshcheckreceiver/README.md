# Research Supplement: OpenTelemetry Collector Contrib -- sshcheckreceiver

- **Track / Cells**: Track G (`G712-G714`)
- **Batch**: `21513-b537` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: OpenTelemetry Collector Contrib, `receiver/sshcheckreceiver` (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/sshcheckreceiver`) and metric documentation (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/sshcheckreceiver/documentation.md`)

## 1. Executive Summary

`sshcheckreceiver` is an active-probing OpenTelemetry Collector Contrib receiver that periodically connects to a configured SSH/SFTP endpoint (`host:port`), performs an SSH handshake (and optional SFTP subsystem check), and emits standardized OpenTelemetry metrics capturing reachability, handshake/SFTP duration, and connection error states. It provides lightweight synthetic monitoring for bastion hosts, jump boxes, SFTP gateways, and fleet nodes without requiring an agent installed on the target host.

## 2. Core Configuration Model

`sshcheckreceiver` follows the standard `scraperhelper` controller pattern (`collection_interval`, `initial_delay`, `timeout`):

- **`endpoint`** (required): Target `<host>:<port>` (e.g., `bastion.internal:22`).
- **`username`** / **`password`** / **`key_file`**: Credentials for SSH authentication. Supports password auth or private key file authentication (including passphrased keys where configured, or unauthenticated banner/handshake probing depending on mode).
- **`known_hosts`** / **`ignore_host_key`**: Controls SSH host-key verification. Production deployments SHOULD pin `known_hosts` rather than setting `ignore_host_key: true` to detect MITM or unexpected host re-provisioning.
- **`check_sftp`** (boolean, default `false`): When enabled, opens an SFTP client session after SSH authentication to verify the SFTP subsystem is responsive, not just `sshd` login.
- **`metrics`**: Fine-grained enable/disable toggles per metric via `mdatagen`-generated `MetricsBuilderConfig`.

## 3. Emitted Metrics and Error Attribution

`sshcheckreceiver` emits `sshcheck.*` metrics with resource attributes identifying the probed endpoint (`sshcheck.endpoint`):

1. **`sshcheck.status`** (Gauge, `1` = up, `0` = down): Indicates whether the SSH probe succeeded on the scrape interval, tagged with error classification attributes on failure.
2. **`sshcheck.duration`** (Gauge, milliseconds): Measures end-to-end SSH connection and authentication latency.
3. **`sshcheck.sftp_status`** (Gauge, `1` / `0`, optional): Emitted when `check_sftp: true`, reporting whether the SFTP subsystem initialized cleanly.
4. **`sshcheck.sftp_duration`** (Gauge, milliseconds, optional): Latency of establishing the SFTP session.
5. **`sshcheck.error`** (Gauge / attribute-tagged failure counter): Captures structured error reasons (connection refused, timeout, host key mismatch, auth failure) so alerts can distinguish network reachability faults from credential rotation drift.

## 4. Operational and Security Considerations

- **Least-privilege probe account**: Configure a dedicated, restricted probe user on target SSH servers (for example, `ForceCommand /bin/false` or `internal-sftp` with no shell/port-forwarding) so leaked collector credentials cannot grant interactive shell access.
- **Secret management**: Supply `key_file` via mounted read-only secrets (e.g., Kubernetes Secret or systemd `LoadCredential`) rather than inline plaintext passwords in collector YAML.
- **Scrape interval vs. `sshd` `MaxStartups`**: Keep `collection_interval` conservative (e.g., 30s-60s) across large fleets to avoid saturating `sshd` `MaxStartups` or triggering `fail2ban` / rate-limiting rules.

## 5. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm `sshcheckreceiver` GitHub URLs resolve and configuration/metric names match upstream `documentation.md`.
