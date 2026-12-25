# Research Supplement: OpenTelemetry Collector Contrib `redisreceiver` (G499-G501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b377` / `G499-G501` (Track G)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, `receiver/redisreceiver/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/redisreceiver/README.md
  - OpenTelemetry Collector Contrib, `receiver/redisreceiver/documentation.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/redisreceiver/documentation.md

## 1. Purpose and Collection Model

`redisreceiver` (stability: `beta` for metrics) connects to a single Redis instance on a configurable schedule, executes the Redis `INFO` command, parses key-value telemetry counters/gauges, and emits OpenTelemetry metrics to the configured pipeline.

## 2. Configuration Surface

- **`endpoint` (required, no default)**: `host:port` of the target Redis instance (for example, `localhost:6379`).
- **`collection_interval` (default `10s`)**: Scrape interval formatted as a Go `time.ParseDuration` string (e.g., `10s`, `1h30m`).
- **`transport` (default `tcp`)**: Network transport (`tcp` or `Unix`).
- **Authentication**: Supports `password` (including Redis >= 6.0 ACL authentication) via collector environment variable expansion such as `${env:REDIS_PASSWORD}`.
- **TLS Settings (`tls`)**:
  - `insecure` (default `true`): Disables client TLS verification by default.
  - `ca_file`, `cert_file`, `key_file`: Certificate authority and client mTLS paths used only when `insecure: false`.

## 3. Default vs. Optional Metrics

Metrics emitted by default (such as `redis.cpu.time` with `state` label, `redis.connections.received`, and `redis.replication.backlog_first_byte_offset`) can be selectively disabled via:

```yaml
metrics:
  <metric_name>:
    enabled: false
```

Optional metrics documented in `documentation.md` are disabled by default and opt-in via `enabled: true`.

## 4. Architecture and Verification Notes

- Never hardcode Redis credentials in collector YAML; inject via `${env:REDIS_PASSWORD}` and set `tls.insecure: false` with explicit `ca_file` whenever scraping over non-loopback networks.
- Because each `redisreceiver` instance targets a single Redis node, configure separate named receiver instances (`redis/primary`, `redis/replica-1`) for multi-node or clustered deployments.
