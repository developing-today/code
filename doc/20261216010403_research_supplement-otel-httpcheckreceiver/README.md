# Research Supplement: OpenTelemetry Collector `httpcheckreceiver`

- **Batch**: `21513-b231` | **Track**: `G` (`G304`-`G306`)
- **Primary Sources**:
  - [opentelemetry-collector-contrib: httpcheckreceiver README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/httpcheckreceiver/README.md)
  - [opentelemetry-collector-contrib: httpcheckreceiver documentation.md](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/httpcheckreceiver/documentation.md)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. G304 -- Component Role and Configuration Surface

The OpenTelemetry Collector `httpcheckreceiver` (canonical component type `http_check`, with legacy alias `httpcheck` still accepted with a deprecation warning) performs active synthetic HTTP/HTTPS probes from inside the Collector pipeline.

- **Top-Level Settings**:
  - `targets` (required): List of probe definitions.
  - `collection_interval` (optional, default `60s`): Scrape cadence (`ns`, `us`, `ms`, `s`, `m`, `h`).
  - `initial_delay` (optional, default `1s`): Startup jitter/delay before the first probe cycle.
- **Per-Target Settings**:
  - `endpoint` (single URL) or `endpoints` (list of URLs); at least one MUST be provided.
  - `method` (optional, default `GET`): HTTP verb (`GET`, `POST`, `PUT`, `PATCH`, etc.).
  - `body` (optional): Request payload for write/RPC probes, with optional Content-Type auto-detection (`{`/`[` -> `application/json`, `=` -> `application/x-www-form-urlencoded`, otherwise `text/plain`, overridden by explicit headers).
  - Standard `confighttp` client options (TLS CA bundle, `insecure_skip_verify`, timeouts, custom headers, proxy settings).

## 2. G305 -- Default and Opt-In Telemetry Metrics

- **Default Metrics**:
  - `httpcheck.status`: Emits one data point per HTTP status class (`1xx`, `2xx`, `3xx`, `4xx`, `5xx`) with value `1` for the matching class and `0` for the other four classes, labeled with `http.url`, `http.method`, `http.status_code`, and `http.status_class`.
  - `httpcheck.duration`: Total request latency for the synthetic probe.
  - `httpcheck.error`: Recorded when transport, DNS, TLS, or timeout failures prevent a valid HTTP response.
- **Opt-In TLS and Timing Breakdown Metrics**:
  - `httpcheck.tls.cert_remaining` (disabled by default): Seconds remaining until X.509 certificate `NotAfter` expiry (negative values indicate an expired certificate; typical alert threshold `< 2592000` seconds / 30 days).
  - Phase timing breakdown (opt-in): `httpcheck.dns.lookup.duration`, `httpcheck.client.connection.duration`, `httpcheck.tls.handshake.duration`, `httpcheck.client.request.duration`, and `httpcheck.response.duration`.
- **Opt-In Response Validation Metrics**: `httpcheck.validation.passed`, `httpcheck.validation.failed`, and `httpcheck.response.size`, tagged by `validation.type` (`contains`/`not_contains`, `json_path` + `equals` via gjson syntax, `min_size`/`max_size`, and `regex`).

## 3. G306 -- Operational Caveats and Spec-Gen Modeling

- **Stateless Independent Probing**: Each target executes independently without shared session state or multi-step browser workflows; it is suited for availability, latency, TLS expiry, and payload-contract checks rather than stateful user journeys.
- **Cardinality and Fan-Out Control**: Because `httpcheck.status` emits 5 time series per endpoint per probe (one per status class), large `endpoints` lists multiplied by short `collection_interval` values can inflate downstream metric cardinality and Collector memory usage; pair with `memory_limiter` and tiered intervals (e.g., `15s`-`30s` critical, `60s` standard, `300s` low-priority).
- **Spec-Gen Invariants**: Any configuration schema or pipeline validator for `httpcheckreceiver` MUST enforce: (1) non-empty `targets` where every target defines `endpoint` or `endpoints`, (2) mutual exclusivity between transport error (`httpcheck.error`) and 5-class status emission, and (3) explicit opt-in flags for `httpcheck.tls.cert_remaining` and phase timing metrics so alerting rules never assume disabled metrics exist.
