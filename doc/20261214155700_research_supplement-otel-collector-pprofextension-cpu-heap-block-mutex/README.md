# Research Supplement: OpenTelemetry Collector `pprofextension` -- Live Go CPU, Heap, Block & Mutex Profiling

- **Batch**: `21513-b164` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G214`-`G216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Performance Profiler Extension (`pprofextension`) - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/pprofextension/README.md), detailing how to expose Go's `net/http/pprof` diagnostic server inside an OpenTelemetry Collector, safely control block and mutex contention profiling overhead, and analyze captured profiles with `go tool pprof`.

## 2. Endpoint Binding & `save_to_file` Capture (`G214`)

- **Loopback-only default**: `pprofextension` listens on `endpoint` (default `localhost:1777`), exposing `/debug/pprof/` (CPU, heap, goroutine, and other Go runtime profiles). Binding to `localhost:` restricts access to the local host, whereas `":<port>"` exposes the endpoint on all network interfaces.
- **Process-lifetime CPU profile (`save_to_file`)**: Optionally configuring `save_to_file` starts CPU profiling when the Collector boots and flushes the captured profile to disk upon graceful termination -- useful for short-lived load-test or benchmark runs where interactive scraping is unnecessary.

## 3. Block & Mutex Contention Profiling Controls (`G215`)

- **Disabled by default for zero steady-state overhead**:
  - `block_profile_fraction` (default `0`): Controls the fraction of goroutine blocking events sampled (delegating to Go's `runtime.SetBlockProfileRate`). Any value `<= 0` disables block profiling.
  - `mutex_profile_fraction` (default `0`): Controls the fraction of mutex contention events sampled (delegating to Go's `runtime.SetMutexProfileFraction`). Any value `<= 0` disables mutex profiling.
- **Selective enablement**: Keep both fractions at `0` in steady-state production and enable non-zero fractions only when investigating lock contention or channel stalls.

## 4. Interactive Profile Triage with `go tool pprof` (`G216`)

- **Heap and CPU inspection**: Engineers inspect live memory allocations via `go tool pprof http://localhost:1777/debug/pprof/heap` or visit `http://localhost:1777/debug/pprof/` to enumerate available profiles.
- **Triage commands**: Because complete call graphs (`web`) can be noisy on busy Collectors, the README recommends starting with `topN` (inspecting flat `%` vs cumulative `cum` columns), filtering with regex via `web <function name>`, and drilling into source-line hot spots with `list` or `weblist <function name>`.

## 5. Actionable Engineering & Ops Takeaways

1. **Keep `pprofextension` bound to `localhost:1777`**: Use `kubectl port-forward` or SSH tunnels rather than binding `0.0.0.0` in production clusters.
2. **Leave `block_profile_fraction` and `mutex_profile_fraction` at `0` by default**: Enable them temporarily during contention investigations to avoid profiling overhead.
3. **Pair `save_to_file` with repeatable Collector load tests**: Capture deterministic before/after CPU profiles when tuning batch processors or OTTL transform rules.

## 6. References

- [Performance Profiler Extension (`pprofextension`) README - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/pprofextension/README.md)
