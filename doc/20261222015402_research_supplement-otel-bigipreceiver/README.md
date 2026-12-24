# Research Supplement: OpenTelemetry Collector Contrib `bigipreceiver`

- **Batch / Track**: `21513-b517` / Track G (`G685-G687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/bigipreceiver

## 1. Purpose and Collection Model

The OpenTelemetry Collector Contrib `bigipreceiver` collects Local Traffic Manager (LTM) telemetry metrics from F5 BIG-IP appliances over the HTTPS iControl REST API. It authenticates against the BIG-IP token endpoint (`/mgmt/shared/authn/login` using the `tmos` login provider), caches the resulting `X-F5-Auth-Token`, and polls LTM statistics endpoints on a configurable interval.

## 2. Configuration Surface

Key configuration options:

- `endpoint` (default `https://localhost`): Base URL of the BIG-IP management interface.
- `username` / `password`: Credentials for the iControl REST API (supply via environment variables or secret mounts).
- `collection_interval` (default `10s`): Polling interval for LTM stats retrieval.
- `timeout` (default `10s`): HTTP request timeout for login and stats calls.
- `tls`: Standard Collector TLS client settings (`ca_file`, `cert_file`, `key_file`, `insecure_skip_verify`).

## 3. Metric Coverage

`bigipreceiver` emits metrics across four primary LTM entity scopes:

- **Virtual Servers** (`bigip.virtual_server.*`): Current/total connections, packet and byte counters, availability, and enabled state.
- **Pools** (`bigip.pool.*`): Active member counts, connection rates, throughput, and availability.
- **Pool Members** (`bigip.pool_member.*`): Per-member connection counts, session/availability status, and traffic volume.
- **Nodes** (`bigip.node.*`): Node-level connection counts, packet/byte counters, and health status.

## 4. Operational Notes

- **Management Plane Load**: The BIG-IP `restjavad` control plane has strict memory and request-rate limits. On appliances hosting hundreds of virtual servers or pool members, increase `collection_interval` (e.g., `30s` to `60s`) to avoid management-plane CPU spikes or 429/503 responses.
- **Least Privilege**: Provision a dedicated read-only BIG-IP account (Auditor role) with API access rather than an administrative user.
