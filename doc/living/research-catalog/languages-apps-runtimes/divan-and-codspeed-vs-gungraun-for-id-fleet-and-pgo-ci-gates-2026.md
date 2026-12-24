# `divan` & CodSpeed vs. `gungraun` for `id`, `fleet` & PGO CI Gates

- **Slug**: `divan-codspeed-vs-gungraun-starter`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [`divan` & CodSpeed (2025–Dec 2026) Deep Dive](./divan-and-codspeed-2025-2026-rust-benchmarking-cpu-instrumentation-walltime-and-ci-noise-2026.md)
  - [`gungraun` (`0.18`–`0.19`, 2025–2026) Deep Dive](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
  - [`cargo-pgo` & BOLT Release Pipeline with `gungraun` Gates](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)

## CI Benchmarking Stack Decision

| Tool                | Measurement Mode                 | Self-Hosted / Free for Private? | Sees PGO/BOLT & SIMD?        | Role in Our Stack                                      |
| :------------------ | :------------------------------- | :------------------------------ | :--------------------------- | :----------------------------------------------------- |
| **`divan` (local)** | Wall-clock + alloc counts        | Yes (MIT/Apache-2.0)            | Yes (on quiet local box)     | Developer-loop micro-benchmark authoring               |
| **CodSpeed (CI)**   | CPU instrumentation + walltime   | SaaS (free OSS, paid private)   | Walltime mode only           | Turnkey OSS PR flamegraphs & regression bot            |
| **`gungraun 0.19`** | Deterministic Valgrind/Callgrind | Yes (100% self-hosted)          | No (instruction/cache model) | Zero-SaaS deterministic PR gate for private/homelab CI |
