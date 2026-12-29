# Track G Research Supplement: OpenTelemetry Collector `prometheusreceiver`

- **Cells**: `G271`, `G272`, `G273`
- **Batch**: `21513-b206` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Embedded Prometheus Scrape Configuration (G271)

The OpenTelemetry Collector Contrib `prometheusreceiver` embeds Prometheus's scrape manager so teams can collect Prometheus exposition endpoints without running a standalone Prometheus server:

- **Drop-In `config` Block**: Standard `prometheus.yml` `scrape_configs`, `relabel_configs` (target-level metadata filtering/rewriting before scraping), and `metric_relabel_configs` (post-scrape series dropping/relabeling) sit directly under `receivers.prometheus.config`.
- **Scope Boundary**: The receiver focuses on scraping and OTLP translation rather than full Prometheus server parity (recording rules, PromQL query engine, and Alertmanager evaluation remain outside the Collector).

## 2. Prometheus-to-OTLP Translation and Native Histograms (G272)

- **Data Model Mapping**: Scraped Prometheus text/OpenMetrics samples are translated into structured OpenTelemetry OTLP metrics (cumulative sums, gauges, histograms, and summaries) with target labels mapped to OTel resource/metric attributes.
- **Native Histograms**: Enabling the feature gate `--feature-gates=receiver.prometheusreceiver.EnableNativeHistograms` allows the receiver to ingest Prometheus native histograms into OTLP exponential histograms.
- **Stateful Pipeline Placement**: When downstream pipelines use stateful processors such as `cumulativetodeltaprocessor` or `metricstarttimeprocessor`, all consecutive samples for a given series must land on the same gateway Collector (typically routed via `loadbalancingexporter` by resource hash).

## 3. Horizontal Scaling with the Target Allocator (G273)

Running multiple identical `prometheusreceiver` replicas without coordination causes every replica to duplicate-scrape the same targets and prevents autoscaling. The OpenTelemetry Operator's **Target Allocator (TA)** solves this in Kubernetes (`StatefulSet`, `DaemonSet`, or `Deployment` modes):

- **Centralized Discovery & Prometheus CRs**: The TA watches `ServiceMonitor`, `PodMonitor`, and `ScrapeConfig` CRDs (when `prometheusCR.enabled: true`) and exposes `/jobs` and `/scrape_configs` over HTTP SD.
- **Consistent-Hashing Sharding**: Using deterministic consistent hashing (`allocation_strategy: consistent-hashing`), the TA distributes targets evenly across active Collector pods with minimal reshuffling on HPA scale-up/scale-down.
- **Sharding Rule**: Avoid combining Prometheus native `$SHARD` sharding with Target Allocator sharding simultaneously; let the TA own target partitioning for each dedicated scraper pool.

## Sources

- OpenTelemetry Documentation, _Target Allocator_: https://opentelemetry.io/docs/platforms/kubernetes/operator/target-allocator/
- OpenTelemetry Blog, _Prometheus and OpenTelemetry -- Better Together_: https://opentelemetry.io/blog/2024/prom-and-otel/
- Dash0 Guide, _Collecting Prometheus Metrics with the OpenTelemetry Collector_: https://www.dash0.com/guides/opentelemetry-prometheus-receiver
- OpenTelemetry Documentation, _Target Allocator_: https://opentelemetry.io/docs/platforms/kubernetes/operator/target-allocator/
- OpenTelemetry Blog, _Prometheus and OpenTelemetry -- Better Together_: https://opentelemetry.io/blog/2024/prom-and-otel/
- Dash0 Guide, _Collecting Prometheus Metrics with the OpenTelemetry Collector_: https://www.dash0.com/guides/opentelemetry-prometheus-receiver
