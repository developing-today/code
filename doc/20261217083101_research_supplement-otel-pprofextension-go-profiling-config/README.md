# Research Supplement: OpenTelemetry Collector `pprofextension`

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b290` / `code-producer-seat` / Track G (`G382`-`G384`)
- **Primary Source**: [Performance Profiler Extension (`pprofextension`) - opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/extension/pprofextension/README.md)

## 1. Configuration Parameters and Activation

`pprofextension` enables Go's `net/http/pprof` HTTP profiling endpoints inside an OpenTelemetry Collector process so operators can collect CPU, heap, goroutine, block, and mutex profiles:

- **`endpoint`** (default `localhost:1777`): TCP bind address for the `pprof` HTTP server. Using `localhost:` restricts access to loopback; `:<port>` binds all network interfaces and should be avoided on untrusted networks (consistent with the Collector's `component.UseLocalHostAsDefaultHost` security posture).
- **`block_profile_fraction`** (default `0`): Sampling fraction for goroutine blocking events (passed to `runtime.SetBlockProfileRate`); values `<= 0` disable block profiling.
- **`mutex_profile_fraction`** (default `0`): Sampling fraction for mutex contention events (passed to `runtime.SetMutexProfileFraction`); values `<= 0` disable mutex profiling.
- **`save_to_file`** (optional): Filesystem path for continuous CPU profiling started when the Collector boots and flushed to disk upon Collector termination.
- **Explicit Service Wiring Required**: Declaring `extensions: pprof:` alone does not start the listener; the extension ID MUST also be listed under `service.extensions: [pprof]`.

## 2. Profile Collection and Analysis Workflow

- **Endpoints**: Browse `http://localhost:1777/debug/pprof/` for all available profiles, or fetch targeted profiles directly via `go tool pprof` (for example, `http://localhost:1777/debug/pprof/heap` or `http://localhost:1777/debug/pprof/profile?seconds=30`).
- **Interactive Analysis**: In `go tool pprof`, `topN` ranks highest-cost functions by flat and cumulative sample percentage, `web` (or `web <regex>`) renders call graphs sized/colored by sample weight, and `list` / `weblist <function>` attributes samples to individual source lines.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the `opentelemetry-collector-contrib` README URL resolves and matches the `pprofextension` settings above.
