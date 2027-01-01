# `cargo-nextest` Archive Sharding & Perfetto CI Pipeline for `developing-today/code`

- **Slug**: `cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code`
- **Category**: Rust CI Engineering, Test Isolation & Trace Observability
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Related Items**:
  - [cargo-nextest (`0.9.150`–`0.9.152`, 2026): Process-Per-Test Isolation, Archive Sharding, Perfetto Traces & `RUSTSEC-2026-0412`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
  - [Perfetto v59: Android/Linux Tracing, Rust SDK & PerfettoSQL (2026)](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
  - [Cargo Hakari 0.9.39 & cargo-llvm-cov 0.9.1 Workspace-Hack & Nextest Hygiene](./cargo-hakari-0939-and-cargo-llvm-cov-091-2025-2026-workspace-hack-feature-unification-mcdc-branch-coverage-and-nextest-sccache-hygiene-for-developing-today-code-2026.md)
  - [cargo-mutants 27.1 `--in-diff` & Nextest CI Pipeline for `id` and `Fleet`](./cargo-mutants-271-in-diff-and-nextest-ci-pipeline-for-id-and-fleet-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Adopting **`cargo-nextest`** (`>= 0.9.152`, Apache-2.0) across the `developing-today/code` Rust workspaces (`id`, `fleet`, `super`, `launchpad`) shifts CI from serial single-process `cargo test` execution to **build-once `.tar.zst` archives**, **partitioned multi-runner execution**, **process-per-test isolation**, and **PerfettoSQL straggler profiling** ([cargo-nextest Home](https://nexte.st/), [cargo-nextest Changelog](https://nexte.st/changelog/)):

1. **Mandatory `RUSTSEC-2026-0412` Floor**: `.config/nextest.toml` must pin `nextest-version = "0.9.152"` (minimum safe floor `0.9.150`). Versions `0.9.125`–`0.9.149` allowed arbitrary code execution during `cargo build` when invoking `cargo nextest run --rerun` against a crafted portable recording via unvalidated `--config` injection ([RUSTSEC-2026-0412](https://rustsec.org/advisories/RUSTSEC-2026-0412.html)).
2. **Build-Once `.tar.zst` Archives & Sharding**: `cargo nextest archive --zstd-long` (128 MiB Zstd long-distance matching window) compresses multi-crate test binaries once so worker shards run `cargo nextest run --archive-file ... --partition hash:m/n` (or `slice:m/n`) without recompiling the workspace `N` times; Cargo doctests still require a separate `cargo test --workspace --doc` job ([cargo-nextest Changelog](https://nexte.st/changelog/)).
3. **PerfettoSQL Straggler Triage**: `cargo nextest store export-chrome-trace latest --group-by slot -o trace.json` emits Chrome Trace Event JSON directly importable into Perfetto UI (`ui.perfetto.dev`) with embedded `args.binary_id`, `args.test_name`, `test_group`, and concurrency counters for automated SQL straggler queries ([Perfetto Traces Docs](https://nexte.st/docs/features/record-replay-rerun/perfetto-chrome-traces/)).

## 2. History & Evolution (2025–2026)

`cargo-nextest` evolved from a fast local `libtest` replacement into a full CI orchestration and observability layer across 2025–2026:

- **Process-Per-Test & Test Groups (`0.9.48`–`0.9.133`)**: Introduced `[test-groups.<name>]` (`max-threads`) as logical semaphores/mutexes across isolated OS processes, `NEXTEST_TEST_GROUP` environment propagation, and the `group(...)` filterset predicate ([Test Groups Docs](https://nexte.st/docs/configuration/test-groups/)).
- **Record, Replay, Rerun & Perfetto Export (`0.9.131`+)**: Added persistent run recording (`NEXTEST_EXPERIMENTAL_RECORD=1`), portable `.zip` recordings, and `cargo nextest store export-chrome-trace` for Perfetto visualization ([Record, Replay, and Rerun](https://nexte.st/docs/features/record-replay-rerun/), [Perfetto Traces Docs](https://nexte.st/docs/features/record-replay-rerun/perfetto-chrome-traces/)).
- **Security Hardening & Cargo Layout v2 (`0.9.150`–`0.9.152`, Oct–Nov 2026)**: Fixed `RUSTSEC-2026-0412` by storing build scope as structured `--flag=value` pairs (invalidating pre-`0.9.150` recordings), fixed dynamic library search path ordering to match Cargo `1.93+` and Cargo build-dir layout v2, ensured dylibs from filtered-out packages remain inside filtered archives (`#3516`), and added `--zstd-long` and JSON Schemas (`cargo nextest self schema test-list|binary-list|user-config`) ([cargo-nextest Changelog](https://nexte.st/changelog/)).

## 3. Architecture, Mechanics & State Models

### 3.1 Build-Once Archive & Partitioning Pipeline

| Pipeline Stage        | Command / Config                                                                                                | Key Invariant & Caveat                                                                                                                                                  |
| --------------------- | --------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Version Gate**      | `.config/nextest.toml`: `nextest-version = "0.9.152"`                                                           | Blocks `RUSTSEC-2026-0412` (`0.9.125`–`0.9.149`) across developer laptops and CI runners                                                                                |
| **Build & Archive**   | `cargo nextest archive --archive-file target/nextest.tar.zst --zstd-long`                                       | Builds workspace test binaries once; `--zstd-long` (128 MiB window) shrinks redundant Rust monomorphized symbols; dylibs from filtered packages stay included (`#3516`) |
| **Sharded Execution** | `cargo nextest run --archive-file target/nextest.tar.zst --workspace-remap . --partition hash:m/n --profile ci` | Each shard extracts into private writable state; `hash:m/n` distributes uniformly by test name hash, while `slice:m/n` partitions contiguously                          |
| **Doctest Companion** | `cargo test --workspace --doc`                                                                                  | Mandatory separate step—`cargo-nextest` intentionally does not execute `rustdoc` doctests                                                                               |
| **Trace Export**      | `cargo nextest store export-chrome-trace latest --group-by slot -o trace.json`                                  | Covers test execution phase only (not `cargo build`); embeds `args.binary_id` and `args.test_name` independent of grouping mode                                         |

### 3.2 Migrating Shared-State & Binary-Path Integration Tests

Because nextest spawns **one OS process per test**, in-process Rust mutexes (`serial_test`, `OnceLock`, `static Mutex`) no longer serialize concurrent tests across processes ([Test Groups Docs](https://nexte.st/docs/configuration/test-groups/)):

1. **Port & Socket Isolation**: Prefer binding ephemeral TCP port `0` (communicating the assigned port via API or `port-file`) or per-test Unix domain sockets inside temporary directories rather than hardcoding ports.
2. **Logical Mutexes via `[test-groups]`**: For truly shared external fixtures (e.g., a single SQLite/PostgreSQL schema or homelab hardware mock), declare `[test-groups.serial-integration] max-threads = 1` and assign matching tests via `[[profile.ci.overrides]]` filtersets (`test-group = "serial-integration"`), optionally combining with `threads-required = 2` for memory-heavy tests ([Per-Test Settings](https://nexte.st/docs/configuration/per-test-overrides/)).
3. **Binary Path Relocation (`NEXTEST_BIN_EXE_*`)**: When running from an extracted `.tar.zst` archive on a different runner path, compile-time `env!("CARGO_BIN_EXE_<name>")` points to the builder machine's absolute path. Read `std::env::var("NEXTEST_BIN_EXE_<name>")` first and fall back to `option_env!("CARGO_BIN_EXE_<name>")` so tests resolve relocated binaries cleanly.

### 3.3 Automated PerfettoSQL Straggler Extraction

Nextest attaches structured `args` (`binary_id`, `test_name`, result status, attempt count, `test_group`) to every `category = 'test'` slice in exported Chrome traces ([Perfetto Traces Docs](https://nexte.st/docs/features/record-replay-rerun/perfetto-chrome-traces/)). CI post-steps can run `trace_processor_shell` against `trace.json` to flag top-10 stragglers:

```sql
SELECT
  EXTRACT_ARG(arg_set_id, 'binary_id') AS binary_id,
  EXTRACT_ARG(arg_set_id, 'test_name') AS test_name,
  ROUND(dur / 1e6, 1) AS duration_ms
FROM slice
WHERE category = 'test'
ORDER BY dur DESC
LIMIT 10;
```

## 4. Benchmarks, Trade-Offs & Failure Modes

- **Build-Once Archive vs. Recompiling Per Shard**: In real-world multi-shard Rust CI evaluations (e.g., `EffortlessMetrics/ripr-swarm#8194`), compiling the same workspace test binaries independently across 4 shards consumed ~64 runner-minutes (`14m10s`–`18m46s` per shard), whereas qualifying a single build-once `cargo nextest archive` recovers ~45+ runner-minutes—_provided_ archive upload/download/extraction latency and uncompressed disk footprint stay bounded ([ripr-swarm #8194](https://github.com/EffortlessMetrics/ripr-swarm/issues/8194)).
- **Archive Size & Transfer Trap**: Unstripped Rust debug test binaries can bloat `.tar.zst` archives to multiple gigabytes; measure `N=2` and `N=3` before jumping to `N=4`, enable `--zstd-long`, and trim debuginfo (`debug = "line-tables-only"`) in the CI test profile so transfer + extraction does not erase sharding gains.
- **Portable Recording Supply-Chain Risk (`RUSTSEC-2026-0412`)**: Even on patched `>= 0.9.150` versions, treat third-party portable recordings as untrusted CI artifacts and never run `--rerun` in privileged release jobs with deployment credentials ([RUSTSEC-2026-0412](https://rustsec.org/advisories/RUSTSEC-2026-0412.html)).
- **Doctest Blind Spot**: Replacing `cargo test` with `cargo nextest run` silently drops all `///` doc-test compilation and execution unless `cargo test --workspace --doc` remains a required gate.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux / macOS / Windows**: Nextest supports all three desktop/CI OSes natively; per-test overrides accept `platform = { host = "...", target = "..." }` filters to tune `slow-timeout` and `leak-timeout` per OS ([Per-Test Settings](https://nexte.st/docs/configuration/per-test-overrides/)).
- **Wasm & Android Targets**: `cargo-nextest` runs host-native test binaries (or custom `target.<triple>.runner` wrappers such as `wasmtime` for `wasm32-wasip2`). For browser `wasm-bindgen-test` suites and Android instrumentation tests, keep dedicated `wasm-pack`/`gradle` lanes alongside nextest rather than forcing them through `.tar.zst` host archives.

## 6. Evidence Classification

### Verified Facts

- `RUSTSEC-2026-0412` affected `cargo-nextest` `0.9.125`–`0.9.149` (arbitrary code execution during `cargo build` via unvalidated `--config` in portable recordings with `NEXTEST_EXPERIMENTAL_RECORD=1`), fixed in `>= 0.9.150` by structured `--flag=value` serialization ([RUSTSEC-2026-0412](https://rustsec.org/advisories/RUSTSEC-2026-0412.html)).
- `cargo nextest archive --zstd-long` enables Zstd long-distance matching (128 MiB window), `0.9.150+` aligns dylib search paths with Cargo `1.93+` and build-dir layout v2, and filtered archives retain dylibs from filtered-out packages (`#3516`) ([cargo-nextest Changelog](https://nexte.st/changelog/)).
- `cargo nextest store export-chrome-trace latest --group-by slot` emits Chrome Trace JSON with `category = 'test'`, `args.binary_id`, and `args.test_name` queryable via PerfettoSQL ([Perfetto Traces Docs](https://nexte.st/docs/features/record-replay-rerun/perfetto-chrome-traces/)).

### Vendor / Author Claims

- `cargo-nextest` documentation states it runs up to 3x faster than `cargo test` on multi-crate Rust workspaces ([cargo-nextest Home](https://nexte.st/)).

### Speculation & Open Questions

- Exact wall-clock speedup for `developing-today/code` (`id`, `fleet`, `super`, `launchpad`) at `N=2` vs. `N=4` shards depends on local runner bandwidth and `.tar.zst` archive size; benchmark `N=2` first with `debug = "line-tables-only"` before scaling to `N=4`.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`developing-today/code` Workspace CI**: Commit `.config/nextest.toml` pinning `nextest-version = "0.9.152"`, a `[profile.ci]` with `fail-fast = false`, `slow-timeout`, and `[test-groups]` for any non-ephemeral integration suites, plus a required `cargo test --workspace --doc` companion step.
- **`id` & `Fleet`**: Audit integration tests for `CARGO_BIN_EXE_*` → `NEXTEST_BIN_EXE_*` fallback and port-`0` binding so build-once `.tar.zst` archives run cleanly on homelab/GitHub runners; export Perfetto traces on slow CI runs and attach top-10 PerfettoSQL stragglers to build summaries.
- **`Roc`, `Launchpad` & `Super`**: Pair nextest's `cargo nextest list` JSON schemas with `cargo-mutants --test-tool=nextest` on security-critical crates (`id-authz`, `id-caps`, `id-sync`) and keep `wasm-bindgen-test` / Android JNI tests in separate target lanes.

## 8. Primary Citations

1. RustSec Advisory Database, _RUSTSEC-2026-0412: cargo-nextest: Arbitrary code execution when rerunning tests from a portable recording_ (Oct 27, 2026): https://rustsec.org/advisories/RUSTSEC-2026-0412.html
2. Nextest Contributors, _cargo-nextest Changelog (`0.9.150`–`0.9.152`, `--zstd-long`, JSON Schemas, Layout v2)_ (2026): https://nexte.st/changelog/
3. Nextest Contributors, _Perfetto traces (`export-chrome-trace`, `--group-by slot`, PerfettoSQL)_ (Mar 2026): https://nexte.st/docs/features/record-replay-rerun/perfetto-chrome-traces/
4. Nextest Contributors, _Test groups for mutual exclusion & Per-test settings_ (2026): https://nexte.st/docs/configuration/test-groups/ and https://nexte.st/docs/configuration/per-test-overrides/
5. EffortlessMetrics/ripr-swarm Issue #8194, _Qualify build-once nextest partitions on the current required Rust suite_ (Oct 2026): https://github.com/EffortlessMetrics/ripr-swarm/issues/8194

## Living Roc Host ABI Cross-Reference

CI test partitioning and host integration suites for `pkgs/id/` exercise host platforms implementing the living Roc host ABI contracts audited at `64db582ebc91`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
