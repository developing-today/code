# Track G Supplement (G79-G81): OpenTelemetry Collector Pipelines -- memory_limiter, Fan-Out & Backpressure

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Metrics, Tracing & Alerting) -- `G79`, `G80`, `G81`
- **Created**: 2026-12-12T12:51:00Z

## 1. Scope & Motivation

The OpenTelemetry Collector processes traces, metrics, and logs through
configured `receivers -> processors -> exporters` pipelines. Under telemetry
spikes or downstream backend outages, unguarded Collector instances accumulate
in-flight batches in heap memory until the container OOM-kills, dropping all
buffered telemetry. Proper processor ordering -- specifically placing
`memory_limiter` first and pairing exporter queues with agent/gateway sizing --
turns silent OOM crashes into observable, bounded backpressure.

## 2. Pipeline Semantics, `memory_limiter` & Scaling (`G79`)

| Component / Rule                     | Collector Behavior                                                                                                                                                       | Operational Implication                                                                                                     |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| **Processor Ordering**               | Data flows strictly in the order listed under `service.pipelines.<type>.processors`; `memory_limiter` MUST be first                                                      | Allows `memory_limiter` to apply backpressure at ingress before downstream processors allocate memory                       |
| **`memory_limiter` Backpressure**    | Polls heap at `check_interval` (e.g., `1s`) against `limit_mib`; refuses new data above limit and records `otelcol_processor_refused_spans` (and per-signal equivalents) | Prevents OOM kills and surfaces overload explicitly as a scrapeable internal metric                                         |
| **Shared-Receiver Fan-Out**          | Referencing one receiver in multiple pipelines creates a single receiver instance feeding a `fanoutconsumer`                                                             | If one downstream pipeline blocks, it stalls the shared receiver and blocks all sibling pipelines attached to that receiver |
| **Per-Pipeline Processor Instances** | Referencing the same processor name in two pipelines creates separate runtime instances; the same processor name cannot appear twice in one pipeline                     | Memory budgets and batch buffers multiply across pipelines                                                                  |
| **Agent vs. Gateway Tiers**          | Agents use smaller memory limits, smaller batch sizes, and shorter timeouts; Gateways hold larger memory for batching and `tail_sampling`                                | Isolates workload hosts from heavy stateful sampling and centralizes backend retry queues (`sending_queue`)                 |

Primary references:

- OpenTelemetry Official Docs -- Collector Architecture (Pipelines, Fan-Out Consumer, Processor Instancing): https://opentelemetry.io/docs/collector/architecture/
- OpenTelemetry Official Docs -- Collector Configuration (Pipeline Processor Ordering): https://opentelemetry.io/docs/collector/configuration/
- OpenTelemetry Official Docs -- Scaling the Collector (`memory_limiter`, `otelcol_processor_refused_spans`, Scrape Sharding): https://opentelemetry.io/docs/collector/scaling/
- OpenTelemetry Official Docs -- Agent-to-Gateway Deployment Pattern (`memory_limiter`, `tail_sampling`, `sending_queue`): https://opentelemetry.io/docs/collector/deploy/other/agent-to-gateway/

## 3. Common Collector Pitfalls (`G80`)

- **Placing `batch` or `tail_sampling` Before `memory_limiter`**: Buffering
  processors upstream of `memory_limiter` can exhaust container RAM before the
  limiter ever sees the spike, causing OOM restarts instead of controlled drops.
- **Sharing One Receiver Across Slow and Fast Pipelines**: Because a shared
  receiver fans out synchronously, a slow or stalled exporter on one pipeline
  backpressures the receiver and starves healthy sibling pipelines.
- **Unsharded Metric Scrape Replicas**: Simply scaling a Collector Deployment
  with identical Prometheus scrape configs causes duplicate scrapes and
  out-of-order samples; shard targets across Collector replicas.

## 4. Telemetry Pipeline Guidelines for ID (`G81`)

1. **Enforce `memory_limiter` as Processor #1 in Every Pipeline**: Set
   `limit_mib` safely below the Kubernetes container memory limit (e.g., ~75-80%
   headroom) and alert on non-zero `otelcol_processor_refused_*` rates.
2. **Use Exporter `sending_queue` With Bounded Batching for Outage Absorption**:
   Configure `sending_queue` and `batch` sizing per tier (small/fast on node
   agents, larger on gateways) to absorb brief backend hiccups without blocking
   application pods.
3. **Isolate Critical Signals & Shard Stateful Scrapers**: Separate high-risk
   experimental exporters onto dedicated pipelines/receivers so they cannot
   stall primary production telemetry, and shard Prometheus scrape targets when
   horizontally scaling Collectors.
   | Component / Rule | Collector Behavior | Operational Implication |
   | --- | --- | --- |
   | **Processor Ordering** | Data flows strictly in the order listed under `service.pipelines.<type>.processors`; `memory_limiter` MUST be first | Allows `memory_limiter` to apply backpressure at ingress before downstream processors allocate memory |
   | **`memory_limiter` Backpressure** | Polls heap at `check_interval` (e.g., `1s`) against `limit_mib`; refuses new data above limit and records `otelcol_processor_refused_spans` (and per-signal equivalents) | Prevents OOM kills and surfaces overload explicitly as a scrapeable internal metric |
   | **Shared-Receiver Fan-Out** | Referencing one receiver in multiple pipelines creates a single receiver instance feeding a `fanoutconsumer` | If one downstream pipeline blocks, it stalls the shared receiver and blocks all sibling pipelines attached to that receiver |
   | **Per-Pipeline Processor Instances** | Referencing the same processor name in two pipelines creates separate runtime instances; the same processor name cannot appear twice in one pipeline | Memory budgets and batch buffers multiply across pipelines |
   | **Agent vs. Gateway Tiers** | Agents use smaller memory limits, smaller batch sizes, and shorter timeouts; Gateways hold larger memory for batching and `tail_sampling` | Isolates workload hosts from heavy stateful sampling and centralizes backend retry queues (`sending_queue`) |
