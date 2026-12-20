# Research Supplement: OpenTelemetry Collector `failoverconnector` -- Priority Levels & Queue Pitfalls

- **Batch**: `21513-b182` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G238`-`G240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes OpenTelemetry Collector Contrib issues and operational guidance for `failoverconnector` ([Issue #34582: `sending_queue` interaction with OTLP exporters](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/34582), [Issue #44518: Error-specific failover conditions](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/44518), and [OTel Collector Resiliency Patterns](https://zenn.dev/taxin/articles/otel-resiliency)), covering priority-level routing, recovery probing, and exporter-queue pitfalls.

## 2. Priority Levels & Automatic Recovery (`G238`)

- **Ordered `priority_levels`**: Configured under `connectors: failover:`, `priority_levels` defines an ordered list of downstream pipeline groups (for example, `[traces/first, traces/also_first]`, then `[traces/second]`, then `[traces/third]`).
- **Failover and failback**: When the active priority level returns an export error, `failoverconnector` shifts traffic to the next lower priority level. Every `retry_interval` (for example, `10s`, spaced by `retry_gap`), the connector probes higher-priority levels so traffic automatically fails back once the primary backend recovers.

## 3. The `sending_queue` Pitfall on OTLP Exporters (`G239`)

- **Why failover can silently fail to trigger (`#34582`)**: By default, `otlp` and `otlphttp` exporters have `sending_queue` enabled. As long as there is space in the exporter's in-memory queue, enqueuing a batch returns `nil` (success) synchronously to `failoverconnector`, even when the remote endpoint is completely down -- so `failoverconnector` never sees an error until the queue fills completely and starts dropping batches.
- **Required configuration**: Disable `sending_queue` on downstream exporters fed by `failoverconnector` (or move buffering upstream of the connector) so synchronous export failures propagate back immediately and trigger failover.

## 4. Scoped Failover Conditions (`G240`)

- **Filtering trigger errors (`#44518`)**: Historically, any returned export error triggered failover, including intentional drops or non-network errors. Recent `failoverconnector` work introduced failover conditions so operators can restrict failover transitions to specific failure classes (such as network failures) rather than every exporter error.

## 5. Actionable Engineering Takeaways

1. **Disable `sending_queue` on downstream `otlp`/`otlphttp` exporters behind `failoverconnector`**: Ensures immediate error feedback so failover activates on the first failed export instead of stalling until queue exhaustion.
2. **Pair `retry_interval` and `retry_gap` conservatively against backend recovery times**: Prevents rapid flapping between primary and backup backends during partial outages.
3. **Test failover end-to-end by stopping the primary OTLP receiver**: Verifies synchronous error propagation across the full pipeline before relying on failover in production.

## 6. References

- [GitHub Issue #34582: Failover connector with OTLP gRPC/HTTP and `sending_queue`](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/34582)
- [GitHub Issue #44518: Trigger failover pipeline for specific error types / conditions](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/44518)
- [OpenTelemetry Collector Resiliency Patterns (`failoverconnector`)](https://zenn.dev/taxin/articles/otel-resiliency)
