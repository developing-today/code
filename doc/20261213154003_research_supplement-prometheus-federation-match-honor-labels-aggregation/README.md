# Research Supplement: Prometheus Federation (`/federate`) -- `match[]`, `honor_labels` & Aggregation

- **Batch**: `21513-b116` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G151`-`G153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Prometheus `/federate` scraping mechanics, label-preservation requirements, and scalability boundaries from [Federation -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/federation/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `/federate` Endpoint, `match[]` & `honor_labels: true`

- **Pull-Based Selected Scraping**: A higher-level or peer Prometheus server scrapes another Prometheus server's `/federate` HTTP endpoint using one or more `params: match[]` instant-vector selectors (for example, `'{job="prometheus"}'` or `'{__name__=~"job:.*"}'`).
- **`honor_labels: true`**: Federation scrape configs MUST set `honor_labels: true` so original `instance`, `job`, and target labels from the source Prometheus are preserved intact rather than overwritten with the federated Prometheus server's own scrape target identity.

### 2.2 Hierarchical vs. Cross-Service Federation & Anti-Patterns

- **Hierarchical Federation**: Leaf Prometheus servers per datacenter or cluster evaluate **recording rules** to aggregate high-cardinality per-instance series into low-cardinality summary series (e.g., `job:http_requests:rate5m`), and a global Prometheus scrapes only those pre-aggregated series via `match[]`.
- **Cross-Service Federation**: One service's Prometheus scrapes a small subset of selected series from another service's Prometheus to combine alerts or dashboards across team boundaries.
- **Not a Full-Replication Mechanism**: Using federation with broad catch-all selectors (such as `'{__name__=~".+"}'`) to mirror an entire Prometheus server causes massive multi-minute HTTP scrapes, missed scrape intervals, and gaps in graphs; full replication or long-term centralization should use **Remote Write** or direct dual-scraping instead.

## 3. Architecture & Operational Guardrails

| Hazard                                                                 | Root Cause                                                                       | Guardrail                                                                                                                |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Source `job`/`instance` labels overwritten by leaf Prometheus hostname | Omitting `honor_labels: true` on the `/federate` scrape job                      | Always set `honor_labels: true` in every federation `scrape_configs` entry                                               |
| Multi-minute `/federate` scrape timeouts and dropped data points       | Federating all raw high-cardinality metrics (`{__name__=~".+"}`) across servers  | Federate only pre-aggregated recording rules (`job:*`) or narrow `match[]` subsets; use Remote Write for full mirroring  |
| Staleness or jagged rates on federated counters                        | Federated scrape interval mismatched with source scrape/rule evaluation interval | Align recording-rule `evaluation_interval` and federated `scrape_interval` and prefer federating pre-computed rates/sums |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Federation -- Prometheus Documentation](https://prometheus.io/docs/prometheus/latest/federation/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Source `job`/`instance` labels overwritten by leaf Prometheus hostname | Omitting `honor_labels: true` on the `/federate` scrape job | Always set `honor_labels: true` in every federation `scrape_configs` entry |
  | Multi-minute `/federate` scrape timeouts and dropped data points | Federating all raw high-cardinality metrics (`{__name__=~".+"}`) across servers | Federate only pre-aggregated recording rules (`job:*`) or narrow `match[]` subsets; use Remote Write for full mirroring |
  | Staleness or jagged rates on federated counters | Federated scrape interval mismatched with source scrape/rule evaluation interval | Align recording-rule `evaluation_interval` and federated `scrape_interval` and prefer federating pre-computed rates/sums |
