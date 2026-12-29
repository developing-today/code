# OpenTelemetry Collector Contrib: Chrony Receiver (`chronyreceiver`)

- **Batch / Cell**: `21513-b630` / Track G (`G832-G834`)
- **Primary Source**: [opentelemetry-collector-contrib `receiver/chronyreceiver/documentation.md`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/chronyreceiver/documentation.md)
- **Component Type**: `chrony` (NTP / `chronyd` tracking metrics scraper)
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and Transport Model

Clock skew across distributed database nodes, consensus clusters, and TLS/JWT validators can silently break ordering guarantees and certificate validation. `chronyreceiver` scrapes local `chronyd` tracking statistics (typically via `unix:///var/run/chrony/chronyd.sock` or local UDP command port) on a configured `collection_interval` and `timeout`, emitting OpenTelemetry metrics for clock offset, skew, stratum, and leap-second status.

## 2. Default vs. Optional Metrics and Attributes

| Metric                 | Default State              | Semantics                                                                 |
| ---------------------- | -------------------------- | ------------------------------------------------------------------------- |
| `ntp.time.correction`  | Enabled by default         | Seconds difference between the local system clock and the reference clock |
| `ntp.skew`             | Enabled by default         | Estimated error bound on the clock frequency                              |
| `ntp.frequency.offset` | Optional (`enabled: true`) | Uncorrected clock drift rate in parts per million (ppm)                   |
| `ntp.stratum`          | Optional (`enabled: true`) | Number of NTP hops from the stratum-1 reference clock                     |
| `ntp.time.root_delay`  | Optional (`enabled: true`) | Total network path delay to the stratum-1 reference system                |

All metrics carry the recommended `leap.status` attribute with string values `normal`, `insert_second`, `delete_second`, or `unsynchronised`.

## 3. Kubernetes DaemonSet & Socket Permission Caveats

1. **Unix Datagram Socket Access**: When running the OpenTelemetry Collector as a non-root Kubernetes DaemonSet scraping host `/var/run/chrony/chronyd.sock` (as noted in upstream issue `#32487`), the mounted socket inherits host filesystem permissions; ensure the Collector container UID/GID has read/write access to the socket directory (for `unixgram` reply sockets) or scrape the localhost UDP command endpoint instead.
2. **Alerting Hygiene**: Enable `ntp.stratum` and alert on `leap.status="unsynchronised"` or sustained `abs(ntp.time.correction)` drift exceeding your cluster's consensus/TTL tolerance.

## 4. References

- [OpenTelemetry Collector Contrib -- `chronyreceiver/documentation.md`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/chronyreceiver/documentation.md)
