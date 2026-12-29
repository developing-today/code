# Research Supplement: Prometheus Remote-Write 2.0 -- `symbols` Interning, Native Histograms & Written Headers

- **Batch**: `21513-b134` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G175`-`G177`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes wire-protocol efficiency improvements, first-class telemetry payloads, and receiver reliability headers from the [Prometheus Remote-Write 2.0 Specification (2.0-rc.7, Experimental)](https://prometheus.io/docs/specs/prw/remote_write_spec_2_0/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Request-Level `symbols` Table & Unified Payload Schema

- **Eliminating Repeated Label Strings**: In Remote-Write 1.0, every time series in a batch repeats its label names and values in full, inflating sender CPU and network egress. Remote-Write 2.0 introduces a new Protobuf message (deprecating the 1.0 message) containing a per-request de-duplicated **`symbols`** string array; individual series reference strings via compact numeric indices into `symbols`.
- **First-Class Metadata, Native Histograms & Start Timestamps**: Whereas 1.0 transmitted metric metadata (`type`, `help`, `unit`) out-of-band under separate configuration and lacked native slots for exponential histograms or created/start timestamps, 2.0 carries metric metadata, **native histograms**, exemplars, and start timestamps inline within the same write request.

### 2.2 Mandatory Reliability Headers & Backwards Compatibility

- **`X-Prometheus-Remote-Write-*-Written` Headers**: To improve delivery accounting and partial-failure visibility, Remote-Write 2.0 mandates that receivers return `X-Prometheus-Remote-Write-*-Written` HTTP response headers reporting how many samples, histograms, and exemplars were accepted.
- **Single-Endpoint Dual-Version Negotiation**: The specification defines backwards-compatible negotiation so senders and receivers can serve both 1.0 and 2.0 on a single HTTP endpoint via standard HTTP content-type/protocol headers during incremental migrations.

## 3. Architecture & Operational Guardrails

| Hazard                                                                       | Root Cause                                                                                              | Guardrail                                                                                                                                                       |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Silent sample drops or miscounted ingestion during partial receiver failures | Ignoring or omitting `X-Prometheus-Remote-Write-*-Written` response headers in custom PRW 2.0 receivers | Enforce and monitor all mandatory `X-Prometheus-Remote-Write-*-Written` response headers on both receiver and sender sides                                      |
| Production regressions from experimental spec churn                          | Enabling PRW 2.0 (`2.0-rc.7`, Experimental) without validating receiver support                         | Keep dual-version (1.0/2.0) negotiation enabled on ingestion endpoints and run end-to-end compatibility tests against the target storage backend before cutover |
| High egress cost under high-cardinality label sets                           | Staying on PRW 1.0 where repeated label strings inflate uncompressed/compressed payloads                | Benchmark PRW 2.0 `symbols` interning alongside native histograms on representative high-cardinality scrape workloads                                           |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Prometheus Remote-Write 2.0 Specification -- Prometheus Documentation](https://prometheus.io/docs/specs/prw/remote_write_spec_2_0/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent sample drops or miscounted ingestion during partial receiver failures | Ignoring or omitting `X-Prometheus-Remote-Write-*-Written` response headers in custom PRW 2.0 receivers | Enforce and monitor all mandatory `X-Prometheus-Remote-Write-*-Written` response headers on both receiver and sender sides |
  | Production regressions from experimental spec churn | Enabling PRW 2.0 (`2.0-rc.7`, Experimental) without validating receiver support | Keep dual-version (1.0/2.0) negotiation enabled on ingestion endpoints and run end-to-end compatibility tests against the target storage backend before cutover |
  | High egress cost under high-cardinality label sets | Staying on PRW 1.0 where repeated label strings inflate uncompressed/compressed payloads | Benchmark PRW 2.0 `symbols` interning alongside native histograms on representative high-cardinality scrape workloads |
