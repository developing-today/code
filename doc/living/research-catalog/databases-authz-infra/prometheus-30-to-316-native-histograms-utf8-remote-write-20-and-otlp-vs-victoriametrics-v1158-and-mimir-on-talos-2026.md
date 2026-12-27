# Prometheus `3.0` to `3.16` (Native Histograms GA, UTF-8, Remote Write 2.0 & OTLP) vs. VictoriaMetrics `v1.129`–`v1.158` and Grafana Mimir on Talos Linux (2026)

- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status:** Living Research Note (verified against Prometheus docs/blog, VictoriaMetrics 2025–2026 changelogs, and 2026 engineering evaluations through December 2026)
- **Scope:** Prometheus `3.0`–`3.16.0` (Native Histograms GA in `v3.8`, NHCB & OpenMetrics 2.0, UTF-8 metric/label names, Remote Write 2.0, direct OTLP receiver), VictoriaMetrics `v1.129`–`v1.158.0` (single-node vs. cluster, partitioned IndexDB partial restores, `vmalert` query timeouts, MetricsQL vs. PromQL edge semantics, Remote Write 2.0 gap, Apache-2.0 vs. Enterprise boundary), Grafana Mimir trade-offs, and metrics stack recommendations for `Fleet`, `Launchpad`, and Talos Linux.

## 1. Executive Summary

Metrics infrastructure on Kubernetes and bare-metal Talos Linux shifted substantially between late 2024 and late 2026. **Prometheus `3.x`** (shipping `v3.0` in November 2024, stabilizing **Native Histograms** in `v3.8` in November 2025, and reaching `v3.16.0` on November 4, 2026) closed its longstanding friction with OpenTelemetry by adding native UTF-8 names, direct OTLP ingestion, and string-interned Remote Write 2.0 ([Announcing Prometheus 3.0](https://prometheus.io/blog/2024/11/14/prometheus-3-0/); [Greptime May 2026](https://greptime.com/blogs/2026-05-09-prometheus-3-and-greptimedb); [PkgPulse 2026](https://www.pkgpulse.com/guides/prometheus-vs-victoriametrics-vs-grafana-mimir-metrics-2026)).

In parallel, **VictoriaMetrics** (`v1.129.0` through `v1.158.0` on December 7, 2026) continued operating as the leading single-binary/low-ops Prometheus-compatible TSDB for long-term retention, adding partitioned IndexDB partial restores (`vmrestore -restoreSince` / `-restorePartitions`), resumable `vmctl` migrations, `vmalert -datasource.queryTimeout`, and Windows ARM64 builds—while retaining three real boundaries teams must account for: **no Remote Write 2.0 ingestion yet** (as of Oct 2026), **intentional MetricsQL `rate()`/`increase()` differences**, and **Enterprise-gated downsampling and multi-retention** ([VictoriaMetrics 2026 Changelog](https://docs.victoriametrics.com/victoriametrics/changelog/changelog_2026/); [Basekick Oct 2026](https://basekick.net/blog/prometheus-alternatives-2026)).

Meanwhile, **Grafana Agent reached end of life on November 1, 2025**, consolidating edge scraping around Grafana Alloy, Prometheus Agent mode, and `vmagent` ([PkgPulse 2026](https://www.pkgpulse.com/guides/prometheus-vs-victoriametrics-vs-grafana-mimir-metrics-2026)).

## 2. Prometheus `3.0`–`3.16` Technical Evolution

### Native Histograms GA (`v3.8+`) & Composite Samples

Classic Prometheus histograms explode cardinality because each fixed `le` bucket becomes a separate float time series. **Native Histograms** reached **stable status in `v3.8.0` (November 2025)**—with `--enable-feature=native-histograms` becoming a no-op from `v3.9` onward, though scraping still requires explicit opt-in via `scrape_native_histograms: true` ([Prometheus Native Histograms Spec](https://prometheus.io/docs/specs/native_histograms/); [Greptime May 2026](https://greptime.com/blogs/2026-05-09-prometheus-3-and-greptimedb)):

- **Sparse exponential bucketing:** Near-zero storage cost for empty buckets, full `float64` dynamic range, mirrored positive/negative buckets plus a configurable zero bucket, and mergeability across histograms sharing exponential schemas.
- **Flavors & SDKs:** Supports counter vs. gauge histograms and `uint64` vs. `float64` (weighted/scaled) counts, plus timestamped exemplars. As of June 2026, official Prometheus instrumentation libraries supporting native histograms cover **Go, Java, and Rust** ([Prometheus Native Histograms Spec](https://prometheus.io/docs/specs/native_histograms/)).
- **NHCB & OpenMetrics 2.0 Friction (Feb 2026):** Converting classic histograms into Native Histograms with Custom Buckets (NHCB) on scrape is CPU-expensive and practically impossible on sharded remote-write pushes; moreover, querying NHCB drops the `_bucket` suffix (`histogram_quantile(0.9, sum(foo{job="a"}))`), breaking "what you see is what you query" until **OpenMetrics 2.0** composite text format and PromQL compatibility expansion mature ([Modernizing Prometheus Composite Samples, Feb 14, 2026](https://prometheus.io/blog/2026/02/14/modernizing-prometheus-composite-samples/)).

### Native UTF-8, Direct OTLP Receiver, and Remote Write 2.0

- **UTF-8 Names & OTLP Ingestion:** Prometheus `3.x` allows native UTF-8 metric and label names (keeping OpenTelemetry dots like `http.server.request.duration` without underscore mangling) and exposes `/api/v1/otlp/v1/metrics` directly via `--web.enable-otlp-receiver` ([Announcing Prometheus 3.0](https://prometheus.io/blog/2024/11/14/prometheus-3-0/); [Greptime May 2026](https://greptime.com/blogs/2026-05-09-prometheus-3-and-greptimedb)).
- **Remote Write 2.0:** Adds string interning (a symbols table referenced by integer indices), formalized metadata/exemplars/created-timestamps/native histograms, and partial-write response headers.
- **Upgrade / Rollback Gotcha:** Prometheus `3.0` changed the TSDB index format; operators **must upgrade to `v2.55` first**, and rollback from `3.x` works **only back to `v2.55`** ([Greptime May 2026](https://greptime.com/blogs/2026-05-09-prometheus-3-and-greptimedb)). Also note late-2026 minor churn such as `v3.16` reverting a `3.15` Kubernetes SD `__meta_kubernetes_service_loadbalancer_ip` change ([Prometheus Releases](https://github.com/prometheus/prometheus/releases)).

## 3. VictoriaMetrics `v1.129`–`v1.158` (2025–2026) Architecture & Operational Gains

VictoriaMetrics (Go, built on Go `1.27.4` in late 2026) ships both a single binary (`vmsingle`, recommended up to `~1M` data points/sec) and a three-component cluster (`vminsert`, `vmselect`, `vmstorage`), paired with `vmagent`, `vmalert`, `vmauth`, `vmctl`, and `vmrestore` ([VictoriaMetrics 2026 Changelog](https://docs.victoriametrics.com/victoriametrics/changelog/changelog_2026/); [Basekick Oct 2026](https://basekick.net/blog/prometheus-alternatives-2026)):

- **2025–2026 Operational Improvements:**
  - `v1.129.0` introduced a new `vminsert`–`vmstorage` RPC protocol, later extended in 2026 with configurable zstd compression (`-rpc.compressLevel`, default `1`) ([VictoriaMetrics 2025 Changelog](https://docs.victoriametrics.com/victoriametrics/changelog/changelog_2025/); [VictoriaMetrics 2026 Changelog](https://docs.victoriametrics.com/victoriametrics/changelog/changelog_2026/)).
  - **Partitioned IndexDB & Partial Restores:** Post-`v1.133.0` partitioned IndexDB enables `vmrestore -restoreSince` and `-restorePartitions` to restore only selected monthly partitions (note: partial restore fails if a backup contains legacy pre-`v1.133.0` IndexDB unless `-allowPartialRestoreWithoutLegacyIndex` is passed).
  - **Alerting & Routing Hardening:** `vmalert -datasource.queryTimeout` prevents stalled HTTP bodies from hanging rule group evaluation indefinitely; `vmauth` gained `src_headers_match_all` / `src_query_args_match_all` for multi-header tenant routing (e.g., `AccountID` + `ProjectID`); stream aggregation reloads now reset only changed configs rather than wiping all aggregation state ([VictoriaMetrics 2026 Changelog](https://docs.victoriametrics.com/victoriametrics/changelog/changelog_2026/)).

## 4. Comparison: Prometheus `3.16` vs. VictoriaMetrics `v1.158` vs. Grafana Mimir

| Dimension                      | Prometheus `3.16.0` (Nov 2026)                                                         | VictoriaMetrics `v1.158.0` (Dec 2026)                                                                                                      | Grafana Mimir                                                  |
| :----------------------------- | :------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------- |
| **Deployment Model**           | Single-node TSDB (HA via duplicate pairs); Agent mode for edge scraping                | Single binary (`vmsingle`, up to `~1M` dps) or 3-tier cluster (`vminsert`/`vmselect`/`vmstorage`)                                          | Distributed microservices backed by object storage (S3/R2/GCS) |
| **Retention & Storage**        | Default 15 days (~1–2 bytes/sample); WAL replay lengthens restarts on huge local disks | Months/years on local NVMe/block storage without requiring object storage                                                                  | Long-term object storage + multi-tenancy at very large scale   |
| **Query Semantics**            | Reference **PromQL** (extrapolates `increase()` to window edges)                       | **MetricsQL** (backwards-compatible with intentional `rate()`/`increase()`/`NaN` differences; whole-integer `increase()` on slow counters) | Reference **PromQL**                                           |
| **Native Histograms & RW 2.0** | Native Histograms GA (`v3.8+`); Remote Write 2.0 supported; direct OTLP receiver       | Accepts RW 1.0 & Prometheus scrape/OTLP; **does not accept Remote Write 2.0 yet** (Oct 2026)                                               | Remote Write + object-storage blocks                           |
| **License / FOSS Boundary**    | **Apache 2.0** (100% OSS)                                                              | **Apache 2.0** core; **Enterprise-only** downsampling, multiple retention periods, `merge_latest_label`, and select TLS/security features  | **AGPLv3**                                                     |

## 5. Benchmarks & Vendor-Claim Hygiene

> **Verification Note:** Treat published efficiency ratios as starting points for your own cardinality tests, distinguishing vendor benchmarks from cross-vendor measurements.

- **Remote Write 2.0 Wire Savings:** KubeCon NA 2024 Prometheus benchmarks reported **`60%` fewer wire bytes, `90%` fewer memory allocations, and `70%` lower CPU** for RW 2.0 vs. RW 1.0 ([Greptime May 2026](https://greptime.com/blogs/2026-05-09-prometheus-3-and-greptimedb)). Separately, VictoriaMetrics' February 2025 benchmark measured **`40%` bandwidth reduction** for RW 2.0 (rising to **`60%`** with zstd) vs. RW 1.0, while observing that upgrading Prometheus `2.x -> 3.x` alone did not significantly reduce base RAM/CPU ([VictoriaMetrics Blog, Feb 2025](https://victoriametrics.com/blog/opentelemetry-prometheus-and-more/)).
- **VictoriaMetrics "Up to 7x Less RAM/Disk":** Widely cited across comparisons, this figure originates from a **vendor benchmark published by VictoriaMetrics' founder** rather than an independent third-party audit ([PkgPulse 2026](https://www.pkgpulse.com/guides/prometheus-vs-victoriametrics-vs-grafana-mimir-metrics-2026); [Basekick Oct 2026](https://basekick.net/blog/prometheus-alternatives-2026)).
- **OTel Collector Agent Overhead:** In VictoriaMetrics' February 2025 test, using OpenTelemetry Collector as a scraping agent incurred significantly higher CPU and memory than `vmagent`/Prometheus Agent, though switching the collector pipeline to push-mode cut its CPU by `1.56x` and memory by `3.23x` ([VictoriaMetrics Blog, Feb 2025](https://victoriametrics.com/blog/opentelemetry-prometheus-and-more/)).

## 6. Concrete Recommendations for `developing-today/code` (`Fleet`, `Launchpad`, Talos Linux)

1. **Default Metrics Topology on Talos Linux:**
   - For **single-cluster short retention (15–30 days)** where exact PromQL semantics, Native Histograms (Rust/Go services in `id` / `Fleet`), and direct OTLP ingestion matter most: run **Prometheus `3.16+`** with `--web.enable-otlp-receiver` and `scrape_native_histograms: true`.
   - For **multi-month retention on homelab/bare-metal Talos + LINSTOR** without operating Mimir or object-storage compaction: run **`vmsingle` (`v1.158+`) + `vmagent` + `vmalert`**, pairing cleanly with `VictoriaLogs` (`v1.57+`) already documented in this catalog—while explicitly auditing any alert rule relying on PromQL `increase()` edge extrapolation and remembering that downsampling/multi-retention require Enterprise.
2. **Instrument Rust & Go Services with Native Histograms:** Because official Rust and Go Prometheus clients both support native histograms as of 2026, use native histograms for latency distributions (e.g., `id` sync, `Launchpad` API, `llm-d` EPP TTFT/ITL) to eliminate bucket-tuning toil and high-cardinality `_bucket` series blowups.
3. **Avoid Deprecated Collectors:** Do not deploy Grafana Agent (EOL Nov 1, 2025); standardize edge scraping on `vmagent`, Prometheus Agent mode, or Grafana Alloy.

## 7. Related Catalog Articles (Verified Siblings)

- [VictoriaLogs `1.57`, VictoriaTraces, and GreptimeDB `1.3.3`–`1.4.0-beta` (2025–2026): High-Cardinality Observability vs. Loki and ClickHouse on Talos and R2](./victorialogs-157-victoriatraces-and-greptimedb-133-140-beta-2025-2026-high-cardinality-observability-vs-loki-and-clickhouse-on-talos-and-r2-2026.md)
- [ClickHouse `25.8` to `26.12` (2025–2026): Iceberg, Vortex, QBit Vectors, Adaptive Codecs, and SharedMergeTree FOSS Boundary](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
- [Cloudflare R2 (2025–2027): Pricing Shift, 100 Gbps Bandwidth, Local Uploads, Data Catalog Billing, and Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
- [Cilium `1.18` to `1.20` and Tetragon `1.8` (2025–2026): eBPF Gateway API, ExternalAuth, TCPRoute, Multi-Pool IPAM & Stateful Runtime Policies](./cilium-118-to-120-and-tetragon-18-2025-2026-ebpf-gateway-api-externalauth-tcproute-multi-pool-ipam-and-stateful-runtime-policies-2026.md)
- [Envoy Gateway `1.6` to `1.9.1` & AI Gateway (2025–2026): CVE-2026-47775, SDS Timeout, Ext-Authz, and Policy Merging vs. Cilium & Istio on Talos](./envoy-gateway-16-to-191-and-ai-gateway-2025-2026-cve-2026-47775-sds-timeout-ext-authz-and-policy-merging-vs-cilium-and-istio-on-talos-2026.md)
- [DRBD `9.3.5`, LINSTOR, Quorum, Split-Brain, and NVMe/TCP Benchmarks](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)

## 8. Verified Primary Sources

1. [Prometheus Blog — Announcing Prometheus 3.0 (November 14, 2024)](https://prometheus.io/blog/2024/11/14/prometheus-3-0/)
2. [Prometheus Specification — Native Histograms (Stable in `v3.8.0`, Go/Java/Rust SDKs)](https://prometheus.io/docs/specs/native_histograms/)
3. [Prometheus Blog — Modernizing Prometheus: Native Storage for Composite Types (February 14, 2026)](https://prometheus.io/blog/2026/02/14/modernizing-prometheus-composite-samples/)
4. [Prometheus Releases (`v3.15`–`v3.16`) — GitHub](https://github.com/prometheus/prometheus/releases)
5. [VictoriaMetrics Docs — CHANGELOG: Year 2026](https://docs.victoriametrics.com/victoriametrics/changelog/changelog_2026/)
6. [VictoriaMetrics Docs — CHANGELOG: Year 2025](https://docs.victoriametrics.com/victoriametrics/changelog/changelog_2025/)
7. [VictoriaMetrics Blog — OpenTelemetry, Prometheus, and More: Which Is Better for Metrics? (February 5, 2025)](https://victoriametrics.com/blog/opentelemetry-prometheus-and-more/)
8. [Greptime Blog — Prometheus 3.0: The Biggest Update in 7 Years (May 9, 2026)](https://greptime.com/blogs/2026-05-09-prometheus-3-and-greptimedb)
9. [PkgPulse — Prometheus vs. VictoriaMetrics vs. Grafana Mimir 2026](https://www.pkgpulse.com/guides/prometheus-vs-victoriametrics-vs-grafana-mimir-metrics-2026)
10. [Basekick — 7 Prometheus Alternatives in 2026: An Honest Comparison (October 12, 2026)](https://basekick.net/blog/prometheus-alternatives-2026)
