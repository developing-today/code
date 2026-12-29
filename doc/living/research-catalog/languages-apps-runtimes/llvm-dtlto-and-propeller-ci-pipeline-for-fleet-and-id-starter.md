# LLVM `DTLTO` & Propeller CI Pipeline for `fleet` and `id`

- **Slug**: `llvm-dtlto-and-propeller-ci-pipeline-for-fleet-and-id-starter`
- **Category**: Build-Farm Distributed LTO & Release Optimization
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [LLVM Propeller & Integrated Distributed ThinLTO (`DTLTO`) vs. LLVM BOLT & AutoFDO (2026)](./llvm-propeller-and-dtlto-distributed-thinlto-vs-bolt-2026.md)
  - [LLVM BOLT Stripped-ELF PLO, Bray Tracing, Parallel DWARF & ARM64 BTI (2026)](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

LLVM's **Integrated Distributed ThinLTO (`DTLTO`)** moves ThinLTO backend distribution directly into LLD's link step via an external distributor process and a JSON job manifest, removing the need for bespoke Bazel or Ninja thin-link build-graph plumbing ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html), [LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html)). As of December 2026, however, upstream LLVM documents three hard constraints that directly shape a `fleet`/`id` CI pipeline: (1) `DTLTO` supports **ELF and COFF only** (no Mach-O or WebAssembly), (2) **basic block sections—the prerequisite for LLVM Propeller—are not currently available under `DTLTO`**, and (3) `DTLTO` cache entries cannot yet be shared with in-process ThinLTO because identical codegen is not yet guaranteed ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html)). Consequently, the pragmatic 2026–2027 architecture is a split release pipeline: adopt `DTLTO` first for C/C++ native dependencies on Linux ELF homelab/Nix builders, while keeping Rust release binaries (`id`, `fleet`) on `cargo-pgo` + post-link LLVM BOLT until `DTLTO` basic-block sections and `rustc` Propeller support mature.

## 2. Architecture & Protocol Contract

### 2.1 End-to-End `DTLTO` Link Flow

1. **Compile phase**: Clang emits ThinLTO bitcode objects (`clang -flto=thin -O2 -c ...`) and standard static archives (`.a`) or thin archives.
2. **Thin-link & archive extraction**: LLD performs the global ThinLTO summary index step and transparently handles bitcode members inside static libraries (`libc.a`) by temporarily extracting referenced members to disk (thin archives require no extraction) ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html)).
3. **JSON job handoff**: LLD writes a JSON job description file and spawns the configured distributor executable (`-fthinlto-distributor=<path>` via Clang, or `--thinlto-distributor=<path>` in ELF LLD), passing distributor args followed by the JSON path ([LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html)).
4. **Blocking distributed execution**: The distributor schedules each backend codegen job across local or remote workers, **blocks until every job completes**, and returns a non-zero exit code on any failure.
5. **Final native link**: LLD ingests each job's primary native object file (`outputs[0]`) and completes the final ELF/COFF link.

### 2.2 CLI Surface & JSON Schema

| Layer                           | Interface / Key                                                                                                                                                  | Exact Behavior & Constraints                                                                                                         |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Clang Driver (ELF)              | `-flto=thin -fuse-ld=lld -fthinlto-distributor=<path> -Xthinlto-distributor=<arg>`                                                                               | Reference local distributor ships at `$LLVMSRC/llvm/utils/dtlto/local.py`; matching Clang + LLD versions required                    |
| ELF LLD Flags (`lld 24.0.0git`) | `--thinlto-distributor=`, `--thinlto-remote-compiler=`, `--thinlto-distributor-arg=`, `--thinlto-remote-compiler-prepend-arg=`, `--thinlto-remote-compiler-arg=` | COFF LLD exposes `/` equivalents; no `clang-cl` driver CLI yet ([LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html))                   |
| JSON `common` Object            | `linker_output`, `args`, `inputs`                                                                                                                                | `common.args[0]` is the compiler executable; `common.args` + `common.inputs` apply to every job                                      |
| JSON `jobs[]` Entry             | `args`, `inputs`, `outputs`                                                                                                                                      | `inputs[0]` = bitcode module, `inputs[1]` = individual summary index (`.thinlto.bc`); `outputs[0]` = primary native `.o`             |
| Sample PGO Flag                 | `--lto-sample-profile=<file>`                                                                                                                                    | Supported in `DTLTO`; other LLD LTO options are silently accepted without effect ([LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html)) |

## 3. History & Ecosystem Status (2025–2026)

- **Traditional Distributed ThinLTO vs. `DTLTO`**: Historically, distributed ThinLTO required build-system-level orchestration (e.g., Bazel rules splitting thin-link, per-module backend actions, and final link). `DTLTO` internalizes that orchestration inside LLD so Make, CMake, Cargo C-dependency builds, and Nix derivations gain distributed ThinLTO without rewriting build graphs ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html)).
- **Active Upstream Velocity (Dec 2026)**: Both `llvm.org/docs/DTLTO.html` (updated `2026-12-22`) and `lld.llvm.org/DTLTO.html` (`lld 24.0.0git`, updated `2026-12-02`) confirm active development, but explicitly mark CodeGen coverage and cache sharing as incomplete.
- **Propeller vs. BOLT for Rust**: In LLVM Discourse discussions, practitioners note that BOLT works post-link across compilers (including `rustc`) and can shorten/remove instructions, whereas Propeller requires compiler support for basic-block sections across both profile collection and optimized rebuilds ([LLVM Discourse](https://discourse.llvm.org/t/is-propeller-necessarily-better-than-bolt/83387)). Upstream Rust discussions (`rustc`) likewise document that native Propeller basic-block-section flags comparable to Clang have remained unimplemented, leaving `cargo-pgo` + BOLT as the working path for Rust ELF binaries ([Rust Internals](https://internals.rust-lang.org/t/add-propeller-support-to-the-rustc-compiler/19757)).

## 4. Failure Modes, Trade-Offs & CI Guardrails

| Risk / Limitation                           | Root Cause in Primary Docs                                                                                                                                                                                                   | CI Mitigation for `fleet` / `id`                                                                                           |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| **Propeller incompatibility under `DTLTO`** | Basic block sections are explicitly unavailable in `DTLTO` CodeGen as of `2026-12-22` ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html))                                                                                  | Keep Propeller gated behind an experimental CI flag; run production Linux ELF layout optimization via post-link BOLT       |
| **Silent option drift & miscompilation**    | Unsupported LLD LTO flags are silently accepted without effect; flags creating extra input/output files cause miscompilation if the distributor does not push/fetch them ([LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html)) | Pin an explicit allowlist of `--thinlto-remote-compiler-arg=` flags in CI and fail builds if unrecognized LTO flags appear |
| **Toolchain skew**                          | Matching Clang and LLD versions are required for `DTLTO` ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html))                                                                                                               | Pin exact `llvmPackages` revision in `flake.nix` so remote workers and the linking host share identical store paths        |
| **ThinLTO cache misses**                    | `DTLTO` cannot yet share ThinLTO cache entries with in-process ThinLTO ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html))                                                                                                 | Use a dedicated `DTLTO` cache namespace in homelab/Nix builders; do not mix with local in-process ThinLTO caches           |
| **No Mach-O / Wasm support**                | `DTLTO` is ELF and COFF only                                                                                                                                                                                                 | Gate `DTLTO` strictly to `x86_64-linux` / `aarch64-linux` ELF targets; keep macOS and Wasm on standard ThinLTO             |

## 5. Cross-Platform, Wasm & Android Implications

- **Linux ELF (`x86_64` / `aarch64`)**: First-class target for `DTLTO` (for C/C++ native deps like SQLite, BoringSSL/ring C stubs, or custom FFI shims) and post-link BOLT for `id` / `fleet` release binaries.
- **Android NDK (ELF)**: Technically ELF, so `DTLTO` applies to native C/C++ JNI libraries when using a matching upstream Clang+LLD toolchain, though standard Android NDK releases typically trail `lld 24.0.0git` and require version verification before enabling.
- **macOS (Mach-O) & WebAssembly (`.wasm`)**: Unsupported by `DTLTO` as of December 2026; retain standard in-process ThinLTO and `wasm-opt` for Wasm bundles.

## 6. Evidence Classification

### Verified Facts

- `DTLTO` distributes ThinLTO backend compilations via an external distributor invoked by LLD during the link step, using a JSON job file containing `common` (`linker_output`, `args`, `inputs`) and `jobs[]` (`args`, `inputs[0]`=bitcode, `inputs[1]`=`.thinlto.bc`, `outputs[0]`=native `.o`) ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html)).
- Static libraries with bitcode members are handled transparently via temporary extraction of referenced members; thin archives require no extraction ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html)).
- As of `2026-12-22`, `DTLTO` supports ELF and COFF only, does **not** support basic block sections (required by Propeller), cannot share cache entries with in-process ThinLTO, and requires matching Clang + LLD versions ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html)).
- ELF LLD `24.0.0git` exposes `--thinlto-distributor`, `--thinlto-remote-compiler`, `--thinlto-distributor-arg`, `--thinlto-remote-compiler-prepend-arg`, `--thinlto-remote-compiler-arg`, and `--lto-sample-profile=<file>`; other LLD LTO options are silently accepted without effect, and extra input/output files can cause miscompilation if unhandled by the distributor ([LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html)).

### Vendor / Community Claims

- LLVM Discourse and Rust Internals contributors report that post-link BOLT works across compilers (including Rust via `cargo-pgo` + BOLT) and can remove/shorten instructions, whereas Propeller requires compiler-level basic-block-section flags not yet exposed in `rustc` ([LLVM Discourse](https://discourse.llvm.org/t/is-propeller-necessarily-better-than-bolt/83387), [Rust Internals](https://internals.rust-lang.org/t/add-propeller-support-to-the-rustc-compiler/19757)).

### Speculation & Open Prototype Questions

- Expected wall-clock speedup from a custom SSH/NATS `DTLTO` distributor across a multi-node homelab Nix cluster vs. `$LLVMSRC/llvm/utils/dtlto/local.py` has not yet been benchmarked on `developing-today/code` C/C++ dependencies.
- Timeline for upstream LLVM adding basic-block-section support to `DTLTO` and `rustc` stabilizing Propeller flags remains unconfirmed.

## 7. Primary Citations

1. [LLVM Project: Distributed ThinLTO (`DTLTO`) Documentation](https://llvm.org/docs/DTLTO.html) — Last updated `2026-12-22`; CLI usage, `local.py`, archive extraction, JSON job schema, distributor exit contract, and explicit ELF/COFF, basic-block-section, and cache-sharing limitations.
2. [LLD Documentation: Integrated Distributed ThinLTO (`DTLTO`)](https://lld.llvm.org/DTLTO.html) — Last updated `2026-12-02` (`lld 24.0.0git`); ELF/COFF flag reference, `--lto-sample-profile=<file>`, silent-option caveats, and extra-file miscompilation warning.
3. [LLVM Discourse: Is Propeller necessarily better than BOLT?](https://discourse.llvm.org/t/is-propeller-necessarily-better-than-bolt/83387) — Post-link BOLT vs. compiler-integrated Propeller trade-offs.
4. [Rust Internals: Add Propeller support to the `rustc` compiler](https://internals.rust-lang.org/t/add-propeller-support-to-the-rustc-compiler/19757) — Status of `rustc` basic-block-section support vs. `cargo-pgo` + BOLT.

## Supplemental: Relevance to `developing-today/code`

- **Fleet**: Homelab and Nix CI builders can prototype a thin `DTLTO` distributor script (wrapping `llvm/utils/dtlto/local.py` semantics over Fleet worker nodes with pinned Nix store paths) to accelerate C/C++ native dependency ThinLTO links on Linux ELF without modifying upstream CMake/Make build graphs, paired with a compile-time ceiling gate in CI.
- **`id`**: Keep Rust release binaries (`pkgs/id`) on standard ThinLTO + `cargo-pgo` + post-link BOLT for Linux ELF releases until `rustc` and `DTLTO` both support basic-block sections; enforce strict LTO flag allowlists so silent LLD flag drops cannot weaken release hardening.
- **Roc & ROC Arcade**: Native Roc host runtimes (Rust/C/Zig) targeting Linux ELF can reuse the same pinned `llvmPackages` toolchain for C host libraries, while Wasm arcade targets stay on standard ThinLTO + `wasm-opt` due to `DTLTO`'s ELF/COFF-only scope.
- **Launchpad (Android) & Super**: Launchpad native Rust/JNI libraries should avoid `DTLTO` until NDK Clang/LLD versions match upstream `DTLTO` releases; Super's local dev builds should never share ThinLTO cache directories with `DTLTO` CI caches to prevent invalidation or codegen mismatch.
