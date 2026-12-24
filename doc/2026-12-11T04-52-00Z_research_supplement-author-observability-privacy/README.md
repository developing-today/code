# Research Supplement: Privacy-Preserving Observability for World Authors (Track I §9)

- **Annotates (frozen record)**: `doc/2026-12-02T19-30-00Z_research_track-i-cross-cutting-gaps/README.md` (§9 _Observability for World Authors_, `OwnerReport` v2)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Cells covered**: `I16` (Bounded metric/trace/log signal surfaces — OpenTelemetry Spec), `I17` (Cryptographic privacy-preserving telemetry — Stanford Prio), `I18` (Multi-party aggregation protocol — IETF PPM / DAP)
- **Audit date**: `2026-12-11` (all external primary URLs verified live HTTP 200)

## 1. Purpose & Non-Duplication Boundary

Track I §9 defined `OwnerReport` v2 to give world authors actionable crash, latency, and quota-pressure signals without enabling per-player surveillance or leaking PII from local-first P2P worlds. This supplement grounds `OwnerReport` v2's signal boundaries and aggregation mechanics in the [OpenTelemetry Specification](https://opentelemetry.io/docs/specs/otel/), [Stanford Prio](https://crypto.stanford.edu/prio/), and the [IETF Privacy Preserving Measurement (PPM) Working Group](https://datatracker.ietf.org/wg/ppm/about/).

## 2. Bounded Signal Surfaces from OpenTelemetry (`I16`)

The [OpenTelemetry Specification](https://opentelemetry.io/docs/specs/otel/) separates telemetry into **Metrics**, **Traces**, and **Logs** with explicit **cardinality limits** and attribute schemas:

1. **Strict Cardinality Caps**: `OwnerReport` v2 MUST forbid unbounded user/session identifiers (`PeerId`, IP address, handle, free-form chat text) as metric attributes. Only closed-set enum dimensions (e.g., `app_version`, `transport_class`, `error_variant`, `tick_bucket_ms`) are permitted.
2. **Coarse Histograms Over Raw Events**: Latency and frame-time telemetry SHOULD use fixed exponential/explicit histogram buckets so world authors diagnose `p95`/`p99` regressions without receiving individual player timestamps that could be correlated with external traffic.
3. **Opt-In Capability**: Emitting `OwnerReport` v2 summaries requires an explicit user-granted capability (`TelemetryCap`) that defaults to **off** in pure local-first P2P sessions and displays the exact serialized payload before upload.

## 3. Cryptographic Private Aggregation: Prio & IETF PPM (`I17`–`I18`)

For community hubs and opt-in author dashboards that want aggregate statistics (e.g., crash rate per world version, feature adoption) without trusting any single collector with individual client reports:

- **[Stanford Prio](https://crypto.stanford.edu/prio/)**: Clients secret-share their bounded measurement vector across two or more non-colluding aggregation servers along with a zero-knowledge **Secret-Shared Non-Interactive Proof (SNIP)** proving the vector is well-formed (e.g., binary 0/1 or within `[0, max_bucket]`). No single server learns any individual client's report, yet malformed/poisoned client submissions are rejected before aggregation.
- **[IETF Privacy Preserving Measurement (PPM)](https://datatracker.ietf.org/wg/ppm/about/)**: Standardizes Prio3 (Verifiable Distributed Aggregation Functions, VDAF) and the Distributed Aggregation Protocol (DAP) with **minimum batch sizes** (`min_batch_size`) so aggregates are never released for small cohorts that could single out an individual player.

| `id` Hosting Shape              | Recommended `OwnerReport` v2 Mechanism                      | Privacy Guarantee                                            |
| ------------------------------- | ----------------------------------------------------------- | ------------------------------------------------------------ |
| Local-first P2P (2–8 friends)   | Local-only diagnostics; manual bug-bundle export            | Zero background exfiltration                                 |
| Single community hub            | Bounded OTel-style histograms + minimum cohort threshold    | No per-user IDs; coarse bucketed aggregates only             |
| Multi-hub / federated ecosystem | IETF PPM / Prio3 VDAF across independent helper aggregators | Cryptographic protection against single-collector compromise |

## 4. Primary Sources (Verified Live 2026-12-11)

- [OpenTelemetry Specification](https://opentelemetry.io/docs/specs/otel/)
- [IETF Privacy Preserving Measurement (PPM) Working Group](https://datatracker.ietf.org/wg/ppm/about/)
- [Stanford Prio — Private, Robust, and Scalable Computation of Aggregate Statistics](https://crypto.stanford.edu/prio/)
