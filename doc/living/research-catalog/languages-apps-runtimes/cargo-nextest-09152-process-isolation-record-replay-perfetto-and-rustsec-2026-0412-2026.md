# cargo-nextest (`0.9.150`–`0.9.152`, 2026): Process-Per-Test Isolation, Archive Sharding, Perfetto Traces & `RUSTSEC-2026-0412`

- **Slug**: `cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md`](./cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md), [`perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md`](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md), [`rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md`](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

`cargo-nextest` (Apache-2.0, `nextest-rs/nextest`) has become the standard Rust test runner for multi-crate workspaces, replacing `libtest`'s single-process thread-pool model with a two-phase list-then-execute architecture that spawns each test in its own OS process ([cargo-nextest Home](https://nexte.st/)). Through late 2026 (`0.9.150` on October 26, 2026 through `0.9.152` on November 13, 2026; `0.9.153` was skipped on December 14, 2026 due to a release issue), nextest expanded far beyond faster local execution into CI build archiving (`.tar.zst`), sliced and hashed sharding (`--partition slice:m/n` and `hash:m/n`), record/replay/rerun workflows with Perfetto trace export, and JSON schemas for machine-readable test and binary lists ([Changelog](https://nexte.st/changelog/), [GitHub Releases](https://github.com/nextest-rs/nextest/releases)).

One security boundary is mandatory for any repository adopting nextest in late 2026: **`RUSTSEC-2026-0412` (`GHSA-vc25-qg58-w57c`)**, disclosed October 26–27, 2026, allowed arbitrary code execution during `cargo build` when running `cargo nextest run --rerun` against an attacker-crafted portable recording in versions `0.9.125` through `0.9.149` ([RUSTSEC-2026-0412](https://rustsec.org/advisories/RUSTSEC-2026-0412.html)). Upgrading to `>= 0.9.150` and pinning `nextest-version = "0.9.150"` (or `0.9.152`) in `.config/nextest.toml` closes the vulnerability and rejects legacy unvalidated recordings.

## Architecture & Execution Model

1. **Two-Phase Discovery & Process-Per-Test Execution**:
   - **List phase**: Nextest invokes Cargo to compile test binaries, then queries each binary (`--list`) to assemble a unified test inventory. In late 2026, if listing exceeds 2 seconds (e.g., antivirus scanning binaries on Windows/macOS), nextest surfaces a progress bar (`#3471`) and exposes `cargo nextest self schema test-list` and `binary-list` JSON schemas (`#3756`, `#3760`) ([Changelog](https://nexte.st/changelog/)).
   - **Execute phase**: Rather than running all tests inside one process per test binary like `cargo test`, nextest schedules individual tests across all binaries concurrently in isolated OS processes. Stragglers in one crate no longer stall the rest of the workspace, and crashing/aborting tests cannot poison sibling tests.
2. **Dynamic Library Search Path Parity with Cargo 1.93**:
   - Cargo `1.93` swapped the dynamic library search order so the Cargo artifact directory precedes `deps/`. Nextest updated its runtime search path ordering to match Cargo `1.93`, preventing subtle `cdylib`/`dylib` resolution mismatches between `cargo test` and `cargo nextest run` ([Changelog](https://nexte.st/changelog/)).
3. **Relocatable Archives & Partitioning**:
   - `cargo nextest archive --archive-file <name>.tar.zst` bundles compiled test binaries, `target/nextest/cargo-metadata.json`, and optional `archive.include` assets (dereferencing symlinked directories as of late 2026, while skipping symlinks inside included directories to avoid broken macOS `.dSYM` dirs) ([Archiving Docs](https://nexte.st/docs/ci-features/archiving/), [Changelog](https://nexte.st/changelog/)).
   - Relocatable integration tests can read `NEXTEST_BIN_EXE_<name>` (introduced in `0.9.113`) instead of compile-time `CARGO_BIN_EXE_<name>`, and target runners can remap paths with `--workspace-remap` and `--extract-to` ([Archiving Docs](https://nexte.st/docs/ci-features/archiving/)).
   - **Sharding (`--partition`)**: `slice:m/n` (added in `0.9.127`) round-robins tests globally across binaries after filtering for balanced buckets; `hash:m/n` hashes `(binary_id, test_name)` deterministically so adding/removing tests does not reshuffle buckets. Older per-binary `count:m/n` is deprecated ([Partitioning Docs](https://nexte.st/docs/ci-features/partitioning/)).
4. **Filtersets, Test Groups & Record/Replay**:
   - Filtersets gained a `group()` predicate (`#3273`) to target concurrency-limited test groups from the CLI, plus stricter adjacency parsing (`not(test(foo))`, `#3367`) ([Changelog](https://nexte.st/changelog/)).
   - Experimental record/replay/rerun (`NEXTEST_EXPERIMENTAL_RECORD=1`) captures test runs for local replay, failing-test reruns, and direct **Perfetto trace export** for timeline bottleneck analysis ([cargo-nextest Home](https://nexte.st/)).

## Design Trade-Offs & Failure Modes

| Dimension         | `cargo-nextest`                                 | Built-in `cargo test` (`libtest`)       | Engineering Trade-Off                                                                                          |
| :---------------- | :---------------------------------------------- | :-------------------------------------- | :------------------------------------------------------------------------------------------------------------- |
| Isolation         | Process-per-test                                | Thread-per-test inside 1 binary process | Eliminates cross-test global state & env races, but breaks tests assuming shared in-process singletons         |
| Doctests          | Not supported natively                          | Supported (`cargo test --doc`)          | CI must run `cargo test --doc` as a separate step ([CheckOps](https://checkops.com/tools/cargo-nextest))       |
| Startup overhead  | Higher per tiny unit test (`fork`/`exec`)       | Near-zero per test                      | Net win on large workspaces/slow integration tests; slight overhead on thousands of sub-millisecond unit tests |
| Cross-machine CI  | `.tar.zst` archives + `slice:m/n` or `hash:m/n` | Manual target copying / ad-hoc filters  | Eliminates redundant compilation on GPU/ARM/Nix test runners                                                   |
| Security boundary | `RUSTSEC-2026-0412` in `0.9.125–0.9.149`        | No portable rerun archive surface       | Must pin `nextest-version = "0.9.150"`+ in `.config/nextest.toml`                                              |

### Key Failure Modes

- **Argument Injection via Untrusted Portable Recordings (`RUSTSEC-2026-0412`)**: Versions `0.9.125–0.9.149` stored build scope arguments verbatim and passed them directly to Cargo on `--rerun`, exposing `--config` keys (`build.rustc-wrapper`, `target.*.runner`, `env.*`, `source.*.replace-with`) before any test executed—even on warm caches. `0.9.150` replaced raw argument forwarding with structured build-scope fields joined to explicit flags (`--package=<value>`) and invalidated pre-`0.9.150` recordings ([RUSTSEC-2026-0412](https://rustsec.org/advisories/RUSTSEC-2026-0412.html)).
- **Shared In-Process Fixture Breakage**: Integration suites that initialize a process-wide lazy static DB pool or port registry once per binary will re-initialize it in every test process under nextest; use nextest's `setup-scripts` or test groups (`max-threads`) to serialize external resources.
- **Hidden Doctest Blind Spot**: Switching CI from `cargo test` to `cargo nextest run` silently drops doctests unless `cargo test --doc` is preserved.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `cargo-nextest 0.9.150` (Oct 26, 2026) fixes `GHSA-vc25-qg58-w57c` / `RUSTSEC-2026-0412`; `0.9.152` shipped Nov 13, 2026 with `--source install-script` setup support and a DoS fix in experimental recording (`#3712`); `0.9.153` (Dec 14, 2026) was skipped ([GitHub Releases](https://github.com/nextest-rs/nextest/releases), [Changelog](https://nexte.st/changelog/)).
  - Supports `slice:m/n` (since `0.9.127`) and `hash:m/n` sharding, `.tar.zst` archives with `NEXTEST_BIN_EXE_<name>` (since `0.9.113`), Cargo `1.93` dylib path ordering, JUnit XML, `cargo-llvm-cov` integration, DTrace/bpftrace probes, and Perfetto trace export ([cargo-nextest Home](https://nexte.st/)).
- **Vendor / Project Claims (Validate on Target Workspace)**:
  - The project homepage states nextest is "up to 3× faster than `cargo test`" ([cargo-nextest Home](https://nexte.st/)). Actual speedup on `developing-today/code` depends on straggler test variance across `id`, `fleet`, `super`, and `launchpad` crates and Linux vs. macOS process-spawn latency.

## Cross-Platform, Wasm & Android Implications

- **Cross-Compilation & Host/Target Split**: `cargo nextest archive --target <TARGET>` paired with `-E 'platform(host)'` cleanly separates host proc-macro/build-script tests on x86_64 Linux builders from target tests executed on ARM64 Linux (`Fleet`), macOS, or specialized runners. Late-2026 binaries metadata records host vs. target build origin (`#3520`) to improve cross-env configuration ([Changelog](https://nexte.st/changelog/), [Archiving Docs](https://nexte.st/docs/ci-features/archiving/)).
- **Wasm & Android**: Browser/Node Wasm tests (`wasm-bindgen-test`) and Android instrumentation tests still require custom runners (`target.*.runner` or Gradle/ADB), though pure-Rust core crates shared with `id` Android and `Roc` platforms benefit directly from host-side nextest sharding and Perfetto trace exports.

## Relevance to `developing-today/code`

- **Workspace CI (`id`, `fleet`, `super`, `launchpad`)**: Adopting `.config/nextest.toml` with `nextest-version = "0.9.152"` and `archive` + `--partition slice:m/n` enables build-once on Nix/GitHub Actions followed by parallel test shards without recompiling Rust crates.
- **Bottleneck Attribution**: Exporting nextest run recordings to Perfetto (see [`perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md`](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)) makes straggler tests and serialized test-group stalls immediately visible on the same timeline tool used for native `id` and `Fleet` profiling.
- **Next Action**: See starter prototype [`cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md`](./cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code.md).

## Primary Sources

- [cargo-nextest Home](https://nexte.st/)
- [cargo-nextest Changelog](https://nexte.st/changelog/)
- [GitHub Releases · nextest-rs/nextest](https://github.com/nextest-rs/nextest/releases)
- [RUSTSEC-2026-0412: Arbitrary code execution when rerunning tests from a portable recording](https://rustsec.org/advisories/RUSTSEC-2026-0412.html)
- [Archiving and reusing builds — cargo-nextest](https://nexte.st/docs/ci-features/archiving/)
- [Partitioning and sharding runs — cargo-nextest](https://nexte.st/docs/ci-features/partitioning/)
- [cargo-nextest Overview — CheckOps (Nov 2026)](https://checkops.com/tools/cargo-nextest)
