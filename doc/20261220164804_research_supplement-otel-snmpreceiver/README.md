# Research Supplement: OpenTelemetry Collector Contrib -- `snmpreceiver` (G619-G621)

- **Batch / Track**: `21513-b467` / Track G (`G619-G621`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `snmpreceiver` Go Package (`https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/snmpreceiver`)
  - OpenTelemetry Collector Contrib `snmpreceiver` README (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/snmpreceiver/README.md`)
  - OpenTelemetry Component Explorer: `snmpreceiver` (`https://explorer.opentelemetry.io/collector/components/contrib/snmpreceiver?type=receiver&version=0.160.0`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Component Overview

`snmpreceiver` is an OpenTelemetry Collector Contrib receiver built on `gosnmp` that supports two telemetry pipelines:

1. **Metrics (Polling)**: Periodically queries an SNMP agent for configured OIDs (scalar and indexed table OIDs) and emits OpenTelemetry metrics.
2. **Logs (Optional Traps / Notifications)**: Optionally listens for inbound UDP SNMP traps and notifications via the `traps` configuration block and emits them as OpenTelemetry log records.

## 2. Polling Configuration and SNMP Protocol Support

| Parameter             | Default  | Description                                        |
| --------------------- | -------- | -------------------------------------------------- |
| `collection_interval` | `10s`    | Interval between SNMP scrape cycles                |
| `timeout`             | `5s`     | Per-request SNMP timeout                           |
| `initial_delay`       | `0s`     | Delay before the first scrape cycle                |
| `version`             | `v2c`    | SNMP protocol version (`v1`, `v2c`, or `v3`)       |
| `community`           | `public` | Community string for `v1` and `v2c`                |
| `max_repetitions`     | `25`     | `GETBULK` max-repetitions count for `v2c` and `v3` |

### SNMPv3 User-Based Security Model (USM) Options

When `version: v3` is configured, `snmpreceiver` supports:

- `user`: USM security name.
- `security_level`: `no_auth_no_priv`, `auth_no_priv`, or `auth_priv`.
- `auth_type`: `MD5`, `SHA`, `SHA224`, `SHA256`, `SHA384`, or `SHA512`.
- `privacy_type`: `DES`, `AES`, `AES192`, `AES256`, `AES192c`, or `AES256c`.

## 3. Trap / Notification Ingestion and Queue Semantics

When the optional `traps` receiver block is enabled for UDP SNMP traps/notifications:

- Inbound notifications are buffered in a **bounded local queue** before being forwarded into the Collector's logs pipeline.
- **Drop-on-full backpressure**: When the local queue is full, newly arriving notifications are dropped rather than growing memory without bound.
- **SNMPv2c Inform Acknowledgement Boundary**: For SNMPv2c `InformRequest` packets, the acknowledgement confirms **local queue admission**, not end-to-end backend delivery. Downstream export failures after admission are not retro-propagated to the SNMP sender.

## 4. Specification and Design Implications for `developing-today/code`

1. **Explicit Ack-Boundary Documentation**: Any receiver that acknowledges protocol-level notifications upon local enqueue must document that ack != durable downstream delivery.
2. **Bounded Ingestion Buffers**: UDP push receivers require explicit bounded queues with deterministic drop-on-full behavior and counters to protect host memory under alert storms.
3. **Legacy vs. Authenticated Modes**: Protocol adapters supporting both unauthenticated/community-string modes (`v1`/`v2c`) and modern authenticated/encrypted modes (`v3` USM) should expose explicit security-level enums and avoid silent downgrade.
