# Research Supplement: OpenTelemetry Collector `zpagesextension` -- Live Diagnostics & Support Bundles

- **Batch**: `21513-b159` (`code-producer-seat`)
- **Track / Cells**: Track G (`G208`-`G210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector core [`zpagesextension` README](https://github.com/open-telemetry/opentelemetry-collector/blob/main/extension/zpagesextension/README.md), detailing its built-in HTTP diagnostic routes (`/debug/*`), latency/error span bucketing in `tracez`, alpha `support_bundle` gatherers, and mandatory security boundaries.

## 2. Built-In `/debug/*` Diagnostic Routes (`G208`)

By default bound to `localhost:55679`, `zpagesextension` exposes six live diagnostic endpoints without requiring external telemetry backends:

- **`/debug/servicez`**: Collector service overview, build/runtime metadata, and navigation links to sibling zPages.
- **`/debug/pipelinez`**: Active pipelines, signal types, mutation status, and wired receivers, processors, and exporters.
- **`/debug/extensionz`** & **`/debug/featurez`**: Active extensions and every feature gate's current state and description.
- **`/debug/tracez`**: Live in-memory span samples bucketed by latency (`0us`, `10us`, `100us`, `1ms`, `10ms`, `100ms`, `1s`, `10s`, `1m`) plus recent error samples. **Warning**: `zpagesextension` is incompatible with `service::telemetry::traces::level: none`.
- **`/debug/expvarz`**: Go runtime metrics and component-registered `expvar` state.

## 3. Alpha Support Bundle Endpoint & Gatherers (`G209`)

Enabling `extensions.zpages.support_bundle` exposes `/debug/v1/supportbundle` (alpha), which builds an in-memory ZIP archive of point-in-time diagnostic files from configured gatherers:

- **Built-in gatherers**: `pprof` (`pprof/heap.pprof`, `pprof/goroutine.pprof`) and `feature_gates` (`feature_gates.yaml`). Individual gatherers can be disabled in config or selectively requested via `?gatherers=pprof` (requesting only disabled/unknown gatherers returns `400`).
- **Single-flight concurrency cap**: The extension builds at most **one** bundle at a time and rejects overlapping requests with HTTP `429 Too Many Requests`.

## 4. Security & Denial-of-Service Boundaries (`G210`)

- **Never expose publicly**: zPages and support bundles expose sensitive host, runtime, feature-gate, and heap/goroutine profile data, and each bundle request consumes CPU and memory with no built-in rate limiter beyond single-flight `429`.
- **Default localhost binding**: Keep `zpagesextension` bound to `localhost` (accessed via `kubectl port-forward` or local admin tunnel), or enforce TLS plus an Collector `auth` extension if network exposure is unavoidable.

## 5. Actionable Engineering & Lint Takeaways

1. **Lint Collector configs so `zpagesextension` binds only to `127.0.0.1` / `localhost` unless TLS + `auth` are configured**: Never expose port `55679` on `0.0.0.0` in production pods.
2. **Keep `service::telemetry::traces::level` above `none` when `zpagesextension` is enabled**: Avoid silent startup or `tracez` failure.
3. **Treat downloaded `/debug/v1/supportbundle` ZIP archives as sensitive operational artifacts**: Heap profiles and span samples may contain in-memory secrets or PII.

## 6. References

- [OpenTelemetry Collector: `zpagesextension` README](https://github.com/open-telemetry/opentelemetry-collector/blob/main/extension/zpagesextension/README.md)
