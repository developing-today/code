# OpenTelemetry Collector Contrib `nsxtreceiver` Research Supplement

- Story: `developing-today/code#21513` (Track G, cells `G784-G786`; parent `#18437`, epic `#20785`)
- Primary Source: OpenTelemetry Collector Contrib `receiver/nsxtreceiver` (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/nsxtreceiver`)
- Supporting Reference: VMware NSX-T Data Center REST API (`/api/v1/transport-nodes`, `/api/v1/logical-switches`)

## 1. Purpose and Scrape Architecture

The OpenTelemetry Collector Contrib `nsxtreceiver` is a pull-based infrastructure receiver that polls a **VMware NSX-T Manager** REST API over HTTPS and emits structured OpenTelemetry metrics describing software-defined networking (SDN) health across transport nodes and logical switches.

On each `collection_interval` (default `1m`), the scraper:

1. Authenticates to the configured NSX-T Manager `endpoint` using HTTP Basic Authentication (`username` / `password` for a dedicated read-only Auditor role) over TLS (`configtls`).
2. Discovers active **transport nodes** (ESXi hosts and Edge nodes) and their physical/overlay network interfaces.
3. Fetches per-node system utilization and per-interface / logical-switch packet counters, emitting metrics tagged with bounded NSX-T resource attributes (`nsxt.node.id`, `nsxt.node.name`, `nsxt.node.type`, `nsxt.interface.name`).

## 2. Configuration Surface

| Field                   | Default                  | Semantics                                                                                  |
| ----------------------- | ------------------------ | ------------------------------------------------------------------------------------------ |
| `endpoint`              | required                 | HTTPS base URL of the NSX-T Manager VIP or node                                            |
| `username` / `password` | required                 | Read-only NSX-T Auditor credentials (injected via env vars, never committed)               |
| `collection_interval`   | `1m`                     | Scrape cadence; keep >= `1m` to respect NSX-T Manager API rate limits                      |
| `timeout`               | `10s`                    | Per-HTTP-request timeout                                                                   |
| `tls`                   | standard `configtls`     | CA certificate bundle for enterprise PKI; avoid `insecure_skip_verify: true` in production |
| `metrics`               | `metadata.yaml` defaults | Per-metric `enabled: true                                                                  | false` overrides |

## 3. Core Metric Taxonomy

- **Transport Node Compute (`nsxt.node.*`)**:
  - `nsxt.node.cpu.utilization`: host/edge CPU utilization broken down by state (`user`, `system`).
  - `nsxt.node.memory.usage`: transport node memory usage (`used`, `available`).
  - `nsxt.node.filesystem.utilization`: storage partition usage on Edge/Manager nodes.
- **Transport Node Network Interfaces (`nsxt.node.network.*`)**:
  - `nsxt.node.network.io`: bytes transmitted/received per interface and direction.
  - `nsxt.node.network.packet.count`: packets transmitted, received, dropped (`dropped`), or errored (`errors`) -- key indicator for overlay MTU mismatch or NIC ring-buffer exhaustion.

## 4. Operational Guardrails

1. **Singleton Scraping**: NSX-T Manager enforces strict API concurrency and rate limits (often ~40-100 req/s). Run `nsxtreceiver` on a single collector replica (or leader-elected target) targeting the Manager VIP rather than a DaemonSet.
2. **Least-Privilege Auditor Role**: Bind the collector to NSX-T's built-in `Auditor` (read-only) role rather than `Enterprise Admin`.
3. **Cardinality Awareness**: Large NSX-T fabrics with thousands of logical ports can multiply per-port time series; disable noisy per-port metrics in `metrics:` if only transport-node and Edge-node health is needed.

## 5. Relevance to `developing-today/code`

`nsxtreceiver` reinforces the singleton-vs-DaemonSet rule for control-plane API scrapers in `fleet`/`atlas` observability stacks: whenever a receiver queries a centralized management plane with strict API rate limits, enforce singleton scheduling and read-only Auditor credentials.
