# Research Supplement: OpenTelemetry Collector Contrib -- `icmpcheckreceiver` (`icmp_check`)

- **Track / Cells**: Track G (`G799-G801`)
- **Batch**: `21513-b604` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib Go Package (`icmpcheckreceiver`): https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/icmpcheckreceiver
  - OpenTelemetry Collector Contrib Releases (component rename PR #45339): https://github.com/open-telemetry/opentelemetry-collector-contrib/releases

## 1. Component Role and Naming Transition

The `icmpcheckreceiver` component in `opentelemetry-collector-contrib` performs synthetic ICMP Echo (ping) probes against configured network targets and emits reachability and round-trip latency telemetry as OpenTelemetry metrics.

To align with the Collector Contrib `snake_case` component naming convention, the receiver type was renamed from `icmpcheckreceiver` to `icmp_check` (PR #45339), while retaining `icmpcheckreceiver` as a deprecated alias for backward compatibility with existing Collector YAML configurations.

## 2. Core Configuration Surface

The receiver's configuration schema centers on a required list of probe targets and per-target/receiver ping parameters:

- **`targets` (required)**: List of hostnames or IP addresses to probe with ICMP Echo requests.
- **`ping_count` (integer)**: Number of ICMP Echo packets sent per scrape/check cycle to each target, controlling statistical sampling for RTT and packet-loss calculations.
- **Scraper / collection schedule**: Inherits standard OpenTelemetry Collector scraper controller settings (such as `collection_interval` and `initial_delay`) to pace synthetic probes without overloading target hosts or intermediate firewalls.

## 3. Operational and Security Deployment Considerations

1. **Privilege model (raw sockets vs. unprivileged ICMP)**: On Linux hosts and containers, sending raw ICMP packets requires either `CAP_NET_RAW` or unprivileged ICMP datagram socket access (`net.ipv4.ping_group_range`). Least-privilege deployments should prefer unprivileged ping groups or minimal `CAP_NET_RAW` rather than full `root` privileges.
2. **ICMP rate-limiting and firewall filtering**: Intermediate routers and cloud load balancers frequently rate-limit or drop ICMP Echo traffic independently of TCP/UDP application health; operators should pair `icmp_check` with `tcpcheck` or `httpcheck` receivers when diagnosing service-level availability vs. L3 reachability.
3. **Config migration hygiene**: New Collector pipelines should reference `icmp_check` in `receivers:` and `service.pipelines.metrics.receivers` rather than the deprecated `icmpcheckreceiver` alias to avoid breaking changes when the deprecated alias is removed in a future Contrib release.
