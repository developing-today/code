# Research Supplement: OpenTelemetry Collector `pprofextension`

- **Batch**: `21513-b353` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G466`-`G468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Performance Profiler Extension (`pprofextension`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/extension/pprofextension

## 1. Architecture and Go `net/http/pprof` Endpoints (G466)

The `pprofextension` exposes Go's standard `net/http/pprof` HTTP profiling endpoints directly from a running OpenTelemetry Collector process so operators can capture live CPU, heap, goroutine, mutex, and block profiles without restarting the binary:

- **Default Listener**: `endpoint: localhost:1777` (loopback-only by default to avoid exposing profiling endpoints on public interfaces).
- **Activation**: Declared under `extensions.pprof` and wired into `service.extensions: [pprof]`.
- **Served Endpoints**:
  - `/debug/pprof/` (HTML index of available profiles)
  - `/debug/pprof/profile?seconds=N` (CPU profile)
  - `/debug/pprof/heap` (memory allocation / live heap profile)
  - `/debug/pprof/goroutine` (stack traces of all active goroutines)
  - `/debug/pprof/block` and `/debug/pprof/mutex` (synchronization contention profiles when enabled)
  - `/debug/pprof/trace?seconds=N` (Go runtime execution trace)
  - `/debug/pprof/cmdline` and `/debug/pprof/symbol`

## 2. Configuration Surface and Startup/Shutdown File Dumps (G467)

Key `pprofextension` configuration fields:

1. **`endpoint`** (`string`, default `"localhost:1777"`): TCP listen address for the pprof HTTP server.
2. **`block_profile_fraction`** (`int`, default `0`): Passed to `runtime.SetBlockProfileRate`; `0` disables block profiling, `1` records every blocking event, `N > 1` samples every `N` nanoseconds blocked.
3. **`mutex_profile_fraction`** (`int`, default `0`): Passed to `runtime.SetMutexProfileFraction`; `0` disables mutex contention profiling, `N > 0` reports on average `1/N` mutex contention events.
4. **`save_to_file`** (`string`, default `""`): Optional filesystem path where the extension captures a continuous CPU profile starting on Collector startup and flushed cleanly on shutdown (mutually exclusive with concurrent HTTP `/debug/pprof/profile` requests because Go allows only one active CPU profiler at a time).

## 3. Operational Safety and Spec-Gen Invariants (G468)

- **Security Posture**: `pprof` endpoints can trigger GC/CPU overhead and expose command-line arguments (`/debug/pprof/cmdline`) and internal stack traces. Production configs keep `endpoint` bound to `localhost:1777` and rely on `kubectl port-forward` or authenticated localhost proxies.
- **Overhead Trade-Off**: Leaving `block_profile_fraction: 0` and `mutex_profile_fraction: 0` avoids runtime contention-tracking overhead until actively debugging lock contention.
- **Config & Runtime Test Targets**:
  1. Verify default configuration binds to `localhost:1777` and serves HTTP `200` on `/debug/pprof/` and `/debug/pprof/heap`.
  2. Verify setting `block_profile_fraction` or `mutex_profile_fraction` to negative values fails validation or normalizes safely without panicking.
  3. Verify configuring `save_to_file` writes a valid non-empty pprof protobuf file on clean Collector shutdown.
  4. Verify `pprof` declared in `extensions:` without inclusion in `service.extensions` does not start the listener on port `1777`.
