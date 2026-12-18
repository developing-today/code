# OpenTelemetry Collector `failoverconnector`: Priority Levels, Retry Probes, and Pipeline Failover

- **Batch**: `21513-b254` (`Track G`, cells `G334`-`G336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose and Pipeline Role

The `failoverconnector` in `opentelemetry-collector-contrib` (`connector/failoverconnector`) bridges an upstream telemetry pipeline (traces, metrics, or logs) to an ordered set of downstream exporter pipelines. Rather than fanning out telemetry to every destination concurrently, the connector routes batches strictly to the highest-priority healthy pipeline level and shifts traffic to lower-priority fallback levels when downstream exporters return errors.

### Architecture Overview

1. **Connector Dual Role**: Acts as an exporter in the ingress pipeline and as a receiver for each configured downstream pipeline referenced in `priority_levels`.
2. **Ordered Priority Tiers**: Each entry in `priority_levels` is a list of pipeline IDs (for example, `[logs/a]` as primary and `[logs/b]` as secondary). If multiple pipelines appear in the same priority tier, the connector fans out within that active tier before failing over to the next tier.
3. **Failure Triggering**: Failover occurs when the active priority level returns an export error synchronously to the connector's consume path (`ConsumeTraces`, `ConsumeMetrics`, or `ConsumeLogs`).

## 2. Core Configuration Parameters

| Parameter         | Role                                                                                  | Operational Guidance                                                                                                                                            |
| ----------------- | ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `priority_levels` | Ordered list of pipeline-ID groups defining primary and fallback tiers                | Place the primary destination first (e.g., `[traces/primary]`) and degraded or local-buffer fallback pipelines in subsequent tiers (e.g., `[traces/fallback]`). |
| `retry_interval`  | Interval between probes attempting to return traffic to a higher-priority level       | Set high enough (e.g., `10s` to `10m`) to avoid thrashing a flapping backend during partial outages.                                                            |
| `retry_gap`       | Staggered spacing between retry probes across multiple higher-priority tiers          | Keeps recovery probes ordered and prevents simultaneous burst retries when several tiers were previously degraded.                                              |
| `max_retries`     | Upper bound on retry attempts before marking a tier unavailable for the current cycle | Bound retries so downstream backpressure does not stall ingress receivers.                                                                                      |

### Minimal Configuration Sketch

```yaml
connectors:
  failover:
    priority_levels:
      - [logs/primary]
      - [logs/secondary]
    retry_interval: 30s
    retry_gap: 5s
```

## 3. Interaction with Exporter Queues and Backpressure

- **Synchronous Error Visibility**: For `failoverconnector` to detect a downstream outage and switch priority levels, the downstream exporter must propagate errors back to the connector. If an exporter wraps sends in an asynchronous sending queue (`sending_queue.enabled: true`) that acknowledges batches immediately upon enqueue, errors happen asynchronously and may not trigger failover until the queue fills and rejects writes.
- **Queueing on the Connector Side**: Recent contrib work tracks enabling queueing at the connector boundary so ingress telemetry can absorb brief transition spikes while still observing per-exporter health deterministically.
- **Protocol Coverage**: Operators should verify error propagation across both `otlp` (gRPC) and `otlphttp` exporters, as transport-level status codes and retry middleware (`retry_on_failure`) determine how quickly a failed batch surfaces to the connector.

## 4. Verification and Operational Guardrails

- **Chaos Testing**: Inject sink unavailability on the primary pipeline and confirm traffic shifts to the secondary tier within bounded latency, then restore the primary and verify return-to-primary after `retry_interval`.
- **Cardinality and Cost Awareness**: Fallback pipelines that write to local storage or a secondary observability vendor should enforce bounded retention or sampling so prolonged primary outages do not exhaust disk or budget.
- **Pipeline Cycle Prevention**: Ensure no downstream pipeline referenced in `priority_levels` routes back into the same `failoverconnector` instance.

## 5. Primary References

- OpenTelemetry Collector Contrib repository (`connector/failoverconnector` and `CHANGELOG.md`): https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md
- OpenTelemetry Collector Contrib `failoverconnector` OTLP gRPC/HTTP issue tracking: https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/34582
