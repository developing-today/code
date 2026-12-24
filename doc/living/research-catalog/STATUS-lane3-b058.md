# Research Library Status Tracker — Lane 3 Batch `b058`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b058`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane3-b058`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `perfetto-v59-agent-mode-callstack-flamecharts-reboot-traces-and-otel-profiling-2026` | Performance Engineering, Android/Linux Profiling & Agentic Diagnostics | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `perfetto-v59-agent-mode-and-android-reboot-tracing-for-id-starter`, `perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026`, `perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade` | `Refs #20785` | Perfetto `v55.1`–`v59.1` adds Trace Processor `--agent` mode (`--format markdown` + `rustc`-style SQL errors), Callstack flamecharts + shared-filter Flamegraph/Call Tree/Functions tabs, Android `persist_trace_across_reboots`, ART heap `pprof` export with R8 flags, and native Linux heap + `traced_perf` sampling; OTel Profiling hit public alpha Mar 2026 | OTel Profiling GA timeline; `trace_processor --agent` CI latency benchmarks |
| `zig-016-to-017-oct-2026-std-io-evented-type-resolution-zig-pkg-and-elf-linker-2026` | Systems Languages, Async I/O, Linkers & Roc Compiler Toolchain | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `zig-017-fork-overrides-and-elf-linker-ci-for-roc-platforms-starter`, `zig-016-to-017-dev-2026-refresh-self-hosted-x86-64-backend-30ms-elf-linker-14ms-build-system-and-addtranslatec-2026`, `roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026` | `Refs #20785` | Zig `0.17.0` shipped Oct 2, 2026 (`0.18-dev` active Dec 2026), cementing `std.Io`/`std.Io.Evented` (`io_uring`/GCD), Mar 2026 type resolution redesign, project-local `zig-pkg` + `--fork`, and active new ELF linker hardening | Zig `0.17.0` ELF linker 16 KB Android alignment test; Roc `0.17.0` pin status |
| `rust-195-to-1100-cfg-select-if-let-guards-nightly-borrow-checker-and-crates-io-security-2026` | Rust Language Evolution, Compiler Ergonomics & Supply-Chain Security | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `rust-195-cfg-select-polonius-nightly-and-supply-chain-hygiene-for-id-starter`, `rust-195-to-1100-1-2026-refresh-never-type-cargo-publish-age-c-variadics-algebraic-fp-and-parallel-frontend-2026`, `starter-rust-1100-1-cargo-publish-age-unused-deps-and-c-variadics-for-id-and-fleet-2026` | `Refs #20785` | Rust `1.95.0`–`1.100.1` stabilized `cfg_select!` (replacing `cfg-if`), `if let` match guards, `const` `fmt::from_fn`/`ControlFlow`, enabled the next-gen borrow checker on nightly (Jul 2026), and highlighted crates.io malicious-crate policy & Sep 2026 targeted maintainer attack advisories | Nightly borrow checker stabilization timeline; workspace `cfg-if` removal audit |

## Starter Drafts Added in `lane3-b058`

- `perfetto-v59-agent-mode-and-android-reboot-tracing-for-id-starter` (`r1`, refresh `2027-03-24`)
- `zig-017-fork-overrides-and-elf-linker-ci-for-roc-platforms-starter` (`r1`, refresh `2027-03-24`)
- `rust-195-cfg-select-polonius-nightly-and-supply-chain-hygiene-for-id-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane3-b059+`

- `elf-symbol-versioning-dlopen-and-c-plugin-abi-hardening-2026` (ELF `DT_VERDEF`/`DT_VERNEED`, `RTLD_LOCAL`, and version-script discipline for C/Rust/Zig shared-library plugins)
- `rust-cs-pgo-vs-llvm-propeller-and-bolt-on-zen5-2026` (Context-Sensitive PGO + AutoFDO/Propeller vs. BOLT layout wins on AMD Zen 5 Threadripper)
- `openblas-0334-vs-blis-and-faer-avx512-zen5-2026` (OpenBLAS `0.3.34` vs. BLIS & pure-Rust `faer` AVX-512 throughput and thread-pool contention)
- `android-17-webview-gpu-and-uniffi-kotlin-coroutines-2026` (Android 17 WebView/GPU surface lifecycle & UniFFI Kotlin coroutine cancellation safety)
