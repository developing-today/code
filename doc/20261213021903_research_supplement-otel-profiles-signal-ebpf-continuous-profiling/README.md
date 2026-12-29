# Research Supplement: OpenTelemetry Profiles Signal & eBPF Continuous Profiling

- **Batch**: `21513-b89` (`code-producer-seat`)
- **Track / Cells**: Track G (`G115`-`G117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement summarizes the **OpenTelemetry Profiles** signal (public Alpha as of March 2026), grounded in [OpenTelemetry Concepts -- Profiles](https://opentelemetry.io/docs/concepts/signals/profiles/) and the [OpenTelemetry Profiles Enters Public Alpha announcement](https://opentelemetry.io/blog/2026/profiles-alpha/). It documents the fourth OTLP telemetry signal alongside traces, metrics, and logs, its eBPF reference profiler architecture, `pprof` interoperability, and bi-directional signal correlation.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Role of the Profiles Signal

Whereas **metrics** detect resource anomalies (CPU/memory spikes) and **traces** map request latency across distributed services, **profiles** record code-level resource consumption -- aggregated stack traces paired with sample counts, timestamps, and metadata -- answering _which functions_ consumed CPU, memory, or wall-clock time.

- **Profile Types**:
  - _On-CPU_: Functions actively executing on processor cores when sampled.
  - _Off-CPU_: Threads blocked or waiting on locks, mutexes, or I/O.
  - _Instrumentation-based_: Language-runtime hooks reporting memory allocations, lock acquisitions, or GC events with stack traces (complementing existing runtime profilers such as Go `pprof` and Java JFR).

### 2.2 OTLP Data Model & Reference eBPF Profiler

- **Unified OTLP Representation**: OpenTelemetry standardizes a vendor-neutral profile data model exported over **OTLP** to the OpenTelemetry Collector or compatible backends, designed to interoperate with `pprof` while balancing wire-size efficiency, deduplicated string/location tables, and readability.
- **Reference eBPF-Based Profiler**: Captures low-overhead, system-wide and application-level stack traces continuously in production across native and interpreted runtimes without requiring per-service code instrumentation, capturing both user-space functions and kernel/syscall stacks.

### 2.3 Bi-Directional Signal Correlation

OpenTelemetry Profiles links directly to traces, metrics, and logs along two orthogonal dimensions:

1. **Request Context Correlation**: Associates profiling samples with a specific `trace_id` / `span_id`, enabling engineers to jump directly from a slow span in a distributed trace to the exact functions executing during that request.
2. **Resource Context Correlation**: Attaches standard OpenTelemetry `Resource` attributes (service name, instance/pod ID, container image, host) so CPU or memory metric spikes link cleanly to the matching service instance's continuous profiles.

## 3. Adoption Guardrails & Operational Trade-Offs

| Dimension                        | Consideration                                                                          | Recommended Guardrail                                                                                                             |
| -------------------------------- | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Signal maturity                  | Profiles is in **Alpha** (wire schema and Collector pipelines may evolve)              | Isolate OTLP Profiles behind dedicated Collector pipelines and version-pin schemas                                                |
| Stack unwinding quality          | Native binaries stripped of frame pointers / unwind tables produce broken stacks       | Compile Rust/C/C++ production builds with `-C force-frame-pointers=yes` or preserve `.eh_frame` / debug symbols for symbolization |
| Profiling overhead vs resolution | Excessively high sampling frequencies inflate CPU overhead and OTLP ingest volume      | Start with conservative continuous sampling rates (e.g., 19-99 Hz prime/non-harmonic frequencies to avoid lockstep aliasing)      |
| Symbol privacy & build metadata  | Symbol tables can reveal internal crate/function names if exported to third-party SaaS | Perform symbolization inside trusted Collector/backend boundaries or restrict exported symbol scopes                              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Profiles -- OpenTelemetry Documentation](https://opentelemetry.io/docs/concepts/signals/profiles/)
- [OpenTelemetry Profiles Enters Public Alpha -- OpenTelemetry Blog](https://opentelemetry.io/blog/2026/profiles-alpha/)
  Whereas **metrics** detect resource anomalies (CPU/memory spikes) and **traces** map request latency across distributed services, **profiles** record code-level resource consumption -- aggregated stack traces paired with sample counts, timestamps, and metadata -- answering _which functions_ consumed CPU, memory, or wall-clock time.
  - _On-CPU_: Functions actively executing on processor cores when sampled.
  - _Off-CPU_: Threads blocked or waiting on locks, mutexes, or I/O.
  - _Instrumentation-based_: Language-runtime hooks reporting memory allocations, lock acquisitions, or GC events with stack traces (complementing existing runtime profilers such as Go `pprof` and Java JFR).
    | Dimension | Consideration | Recommended Guardrail |
    | --- | --- | --- |
    | Signal maturity | Profiles is in **Alpha** (wire schema and Collector pipelines may evolve) | Isolate OTLP Profiles behind dedicated Collector pipelines and version-pin schemas |
    | Stack unwinding quality | Native binaries stripped of frame pointers / unwind tables produce broken stacks | Compile Rust/C/C++ production builds with `-C force-frame-pointers=yes` or preserve `.eh_frame` / debug symbols for symbolization |
    | Profiling overhead vs resolution | Excessively high sampling frequencies inflate CPU overhead and OTLP ingest volume | Start with conservative continuous sampling rates (e.g., 19-99 Hz prime/non-harmonic frequencies to avoid lockstep aliasing) |
    | Symbol privacy & build metadata | Symbol tables can reveal internal crate/function names if exported to third-party SaaS | Perform symbolization inside trusted Collector/backend boundaries or restrict exported symbol scopes |
