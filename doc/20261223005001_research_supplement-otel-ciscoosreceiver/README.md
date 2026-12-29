# Research Supplement: OpenTelemetry Collector Contrib -- Cisco OS Receiver (`ciscoosreceiver`)

- **Batch**: `21513-b560` (Track G, items `G742-G744`)
- **Primary References**:
  - [OpenTelemetry Ecosystem Explorer: Cisco OS Receiver](https://explorer.opentelemetry.io/collector/components/contrib/ciscoosreceiver)
  - [opentelemetry-collector-contrib CHANGELOG.md](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Component Role and Stability

The Cisco OS Receiver (`ciscoosreceiver`, distributed in `opentelemetry-collector-contrib`) is an alpha-stage metrics receiver designed to collect telemetry from Cisco network devices over SSH connections. Rather than requiring an external exporter or SNMP-only bridge, the receiver uses a modular multi-scraper architecture to execute device telemetry queries and emit native OpenTelemetry OTLP metrics directly into a Collector pipeline.

## 2. Naming Conventions and Lifecycle Notes

The `opentelemetry-collector-contrib` changelog tracks both the component's initial donation skeleton (configuration, factory, and README) and a naming-convention alignment (`#42647`) renaming the component type from `ciscoosreceiver` to `ciscoos` in Collector configurations. Operators upgrading across contrib releases should verify the configured receiver type key (`ciscoos` vs. legacy `ciscoosreceiver`) and review the repository README for canonical YAML keys, because alpha components may not yet expose a complete registry configuration schema.

## 3. SSH-Based Multi-Scraper Architecture

Collecting network infrastructure telemetry via SSH introduces distinct operational trade-offs compared to pull-based HTTP/gRPC exporters:

1. **Session and Credential Management**: Each target device requires authenticated SSH access, connection reuse or pooling, and explicit timeouts so unresponsive network hardware does not stall other scrapers.
2. **Modular Scrapers**: Splitting device metrics across independent scrapers enables selective collection of interface, system, or routing metrics while isolating parsing failures per Cisco OS variant.
3. **Native OTLP Output**: Normalizing CLI/SSH command output directly into OTLP metrics eliminates intermediate Prometheus-to-OTLP translation hops.

## 4. Relevance to developing-today/code

For `fleet` and homelab/network telemetry pipelines in `developing-today/code`:

1. Agentless SSH scrapers provide a practical pattern for collecting metrics from closed or appliance network devices that cannot run a local OpenTelemetry agent.
2. Tracking component type-name migrations (such as `ciscoosreceiver` -> `ciscoos`) is critical when validating Collector YAML configs in CI.
