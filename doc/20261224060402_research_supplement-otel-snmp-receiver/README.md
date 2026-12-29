# OpenTelemetry Collector Contrib: SNMP Receiver (`snmpreceiver`)

- **Primary Source**: [opentelemetry-collector-contrib `snmpreceiver` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/snmpreceiver/README.md) and [Go Package Documentation](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/snmpreceiver)
- **Batch / Track**: `21513-b619` / Track G (`G817-G819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Dual Pipeline Architecture

The OpenTelemetry Collector Contrib `snmpreceiver` gathers telemetry from SNMP-enabled network devices and hosts using a Go SNMP client (`gosnmp`). It supports two independent operating modes configured separately:

1. **Metrics Polling (Top-Level Configuration)**: Periodically queries target hosts over SNMP `v1`, `v2c` (default), or `v3` and maps OID values and indexed SNMP tables into OpenTelemetry metrics and resource attributes.
2. **Notification Listener (Optional `traps` Block)**: Listens over UDP for incoming SNMP notifications (`v1`, `v2c`, and `v3` traps, plus `v2c` informs; SNMPv3 informs are unsupported) and emits them as OpenTelemetry logs.

## 2. Core Polling and Security Configuration

- **Scheduling and Request Limits**:
  - `collection_interval` (default `10s`), `timeout` (default `5s`), and `initial_delay` (default `0s`), each parsed via Go `time.ParseDuration`.
  - `max_repetitions` (default `25`): bounds `GETBULK` iterations for SNMP `v2c` and `v3`.
- **Protocol Security**:
  - For `v1` and `v2c`, authentication uses `community` (default `public`).
  - For `v3`, `community` is unavailable; instead, configure `user` and `security_level` (`no_auth_no_priv` default, `auth_no_priv`, or `auth_priv`), with `auth_type` (`MD5`, `SHA`, `SHA224`, `SHA256`, `SHA384`, `SHA512`) and `privacy_type` (`DES`, `AES`, `AES192`, `AES256`, `AES192c`, `AES256c`).

## 3. Trap/Inform Delivery Semantics and Operational Takeaways

- **Bounded Local Queue**: Incoming notifications are buffered in a bounded local queue; when full, new notifications are dropped. A `v2c` inform is acknowledged upon local queue admission rather than end-to-end backend delivery, and downstream pipeline failures are reported without automatic retries.
- **Credential Hygiene**: Keep `include_community` disabled in the `traps` listener so SNMP community strings are not leaked into emitted telemetry attributes, and restrict `versions` explicitly (default loopback bind address accepts local traffic only).
