# Research Supplement: OpenTelemetry Collector -- `expvarreceiver`

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track G (`G724-G726`)
- **Batch**: `21513-b546` (`offset-producer-seat`)
- **Primary Source**:
  - OpenTelemetry Collector Contrib `expvarreceiver` package documentation: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/expvarreceiver

## 1. Purpose, Stability, and Telemetry Model (G724)

The OpenTelemetry Collector Contrib **`expvarreceiver`** (`receiver/expvarreceiver`) scrapes JSON-encoded diagnostic variables exposed by Go's standard `expvar` HTTP handler and translates them into OpenTelemetry metrics.

- **Stability**: `alpha` for `metrics` (available in the `contrib` distribution).
- **Primary Data Source**: Extracts Go runtime memory and garbage-collection telemetry from the `memstats` JSON object exposed by `expvar` (corresponding to Go's `runtime.MemStats`).
- **Architecture**: Operates as a pull-based scraper (`scraperhelper`) issuing periodic HTTP GET requests against a single target endpoint per receiver instance.

## 2. Configuration Surface and Defaults (G725)

With zero explicit settings (`receivers: { expvar: {} }`), `expvarreceiver` uses conservative localhost defaults suitable for sidecar or local-agent deployment:

| Parameter             | Default                            | Role                                                                                                             |
| --------------------- | ---------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `endpoint`            | `http://localhost:8000/debug/vars` | Target HTTP URL serving Go `expvar` JSON                                                                         |
| `collection_interval` | `1m` (`60s`)                       | Polling cadence between HTTP scrapes                                                                             |
| `initial_delay`       | `1s`                               | Startup delay before the first scrape executes                                                                   |
| `timeout`             | `3s`                               | Per-scrape HTTP client timeout                                                                                   |
| `metrics`             | Receiver defaults                  | Per-metric enable/disable map (e.g., `process.runtime.memstats.total_alloc`, `process.runtime.memstats.mallocs`) |

Because `expvarreceiver` embeds the OpenTelemetry Collector core `confighttp` client configuration, operators can also configure custom HTTP paths (e.g., `http://localhost:8000/custom/path`), TLS settings, authentication headers, and proxy behavior using standard Collector HTTP client options.

## 3. Operational Patterns and Spec Constraints (G726)

- **Endpoint Exposure Safety**: Go's `/debug/vars` endpoint frequently exposes `cmdline` and process-internal variables alongside `memstats`. Production deployments should bind the `expvar` listener to loopback (`localhost`) or an internal admin port and scrape via a local Collector sidecar rather than exposing `/debug/vars` publicly.
- **Cardinality & Noise Control**: Use the `metrics.<name>.enabled` toggle to disable high-churn or redundant `process.runtime.memstats.*` counters when only heap allocation or GC pause metrics are required.
- **Scrape Budget Alignment**: Ensure `timeout` remains strictly less than `collection_interval` (e.g., `timeout: 1s` with `collection_interval: 30s`) so slow or stalled Go processes do not cause overlapping scrape backlogs.
- **Multi-Target Scaling**: Because each `expvar` receiver instance targets one `endpoint`, scraping multiple Go services on one host requires named receiver instances (`expvar/svc_a`, `expvar/svc_b`) registered in the `metrics` pipeline.

## 4. Engineering Takeaways for Observability Specs

- **Reuse `confighttp` for Pull Scrapers**: Embedding core HTTP client settings guarantees uniform TLS, timeout, and auth semantics across receivers.
- **Keep Zero-Config Safe**: Defaulting to `http://localhost:8000/debug/vars` with a `3s` timeout and `1m` interval prevents accidental network scanning or aggressive polling out of the box.
- **Isolate Debug Endpoints**: Document loopback-only binding requirements whenever specs recommend `expvar` scraping for Go services.
