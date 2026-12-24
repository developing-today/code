# Windows PE/COFF Fast Linking (`lld-link` vs. `link.exe`), PDB GHASH, Reproducibility & Rust `windows-msvc` (2026)

- **Slug**: `windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026`
- **Category**: Dynamic Linking, PE/COFF ABI Boundaries & Linker Performance
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Windows `lld-link` `/DEBUG:GHASH` & Reproducible PE/COFF CI Gate for Rust Starter](./windows-lld-link-ghash-and-reproducible-coff-ci-gate-for-rust-starter.md)
  - [Wild Linker & `libwild` (2025–2026) vs. `mold` and `lld`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
  - [`mold` 2.42.1 Rust Rewrite & `--emit-relocs` vs. `wild` and `rust-lld`](./mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

While Linux ELF builds have achieved 1.5–4× link-time speedups via **`mold`** and **`wild`** (~2.5× faster than `ld.lld` on `clang-23` Release+Asserts per MaskRay's April 2026 benchmarks), **Windows PE/COFF** linking remains an entirely different engineering problem ([Windows PE/COFF Fast-Linking Strategy — forge-ci/reld#91, Aug 26, 2026](https://github.com/forge-ci/reld/issues/91)). Both `wild` and `mold` are ELF-focused; PE/COFF requires **PDB/CodeView** debug merging, import libraries, `dllimport` thunks, **SEH/`.pdata`** unwind tables, **`/GUARD:CF`** (Control Flow Guard), resources, manifests, and delay-load tables. Inside LLVM, **`lld/COFF` (`lld-link`)** is a standalone 38-file linker sharing zero code with `lld/ELF/` (only `lld/Common/`, 1,291 LOC), with 2025–2026 development centered on **ARM64EC/ARM64X** and **COFF DTLTO** (`/thinlto-distributor:`) ([forge-ci/reld#91](https://github.com/forge-ci/reld/issues/91), [LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html)). Notably, Rust's **`x86_64-pc-windows-msvc` default `lld-link` tracking issue (`rust-lang/rust#71520`)** had all six listed blockers closed by Dec 2024 and has remained stalled primarily for lack of a rigorous 2024–2026 `lld-link` vs. MSVC `link.exe` benchmark ([rust-lang/rust#71520](https://github.com/rust-lang/rust/issues/71520)).

## 2. `lld-link` Performance Pipeline & PDB Bottlenecks

- **Built-In Telemetry**: `lld-link /time` and `--time-trace=` emit Chrome-tracing profiles across `inputFile`, `lto`, `gc`, `icf`, `codeLayout`, `outputCommit`, `symbolGather`, `symbolStrings`, `write`, and PDB phases (`totalPdbLink`, `addObjects`, `typeMerging`, `loadGHash`, `mergeGHash`, `symbolMerging`, `publicsLayout`, `tpiStreamLayout`, `diskCommit`) ([forge-ci/reld#91](https://github.com/forge-ci/reld/issues/91)).
- **Parallel PDB Type Merging (`/DEBUG:GHASH`)**: Historically, serial CodeView type merging dominated Windows debug links. Parallel GHASH merging (`D87805` / `D55585`) cut Type Merge from **19.21 s → 7.42 s → 5.29 s** (8-byte buckets) → **4.20 s** (8-byte buckets + 2 MB pages), complemented by `parallelFor`/`parallelSort` in `GSIStreamBuilder.cpp` for Publics layout.
- **Shallow Multi-Threading**: `/threads:N` configures `parallel::strategy = hardware_concurrency(N)` and seeds `/opt:lldltojobs`, defaulting to all hardware threads; however, significant sections of `lld/COFF` remain serialized compared to `wild`/`mold`.

## 3. Deterministic & Reproducible Windows Builds

- **Content-Hashed PDB GUIDs**: `lld/COFF/PDB.cpp` sets `setHashPDBContentsToGUID(true)` unconditionally—computing the PDB GUID from **`xxh3-64`** of the full PDB plus ASCII `"LLD PDB."`, hardcoding `Age = 1`, and omitting wall-clock timestamps (also driving the PE CodeView `BuildID`).
- **Required Flags & Open Gaps**: Byte-identical Windows outputs require pairing compiler `/Brepro` with `lld-link /TIMESTAMP` (as Chromium ships in `build/config/win/BUILD.gn`). LLVM's convenience `/reproducible` umbrella switch (`#43218`) remains open, Rust still tracks Windows reproducibility bugs (`rust-lang/rust#129080`), and LLVM's per-process `hash_combine` address seed is an ambient nondeterminism hazard audited via `LLVM_ENABLE_REVERSE_ITERATION` ([forge-ci/reld#91](https://github.com/forge-ci/reld/issues/91)).

## 4. Failure Modes & Cross-Platform Implications

- **Rust `.rlib` Handling**: `rustc` emits standard COFF objects inside `.rlib` (`ar`) archives whose `.rmeta` member linkers simply skip—so any COFF-compliant linker works with Rust via `[target.x86_64-pc-windows-msvc] linker = "lld-link.exe"` without Rust-specific format extensions.
- **No Drop-In ELF Speedup on Windows**: Teams expecting `wild`/`mold` sub-second link times on Windows CI hit a wall until either `lld/COFF` is further parallelized or a dedicated PE/COFF linker matures; furthermore, `clang-cl` lacks a direct DTLTO wrapper, requiring direct `lld-link /thinlto-distributor:` invocation ([LLD DTLTO](https://lld.llvm.org/DTLTO.html)).

## 5. Concrete Relevance to `developing-today/code`

- **Cross-Platform Desktop Builds (`id`, `launchpad`, Roc Arcade)**: Windows MSVC release and dev builds should explicitly enable `lld-link.exe` with `/DEBUG:GHASH` and `--time-trace=` profiling in CI, and adopt `/Brepro` + `/TIMESTAMP` for reproducible Windows artifacts.
- **DLL / Plugin ABI Hygiene**: Any Windows DLL plugin boundary (Roc hosts, native audio/GPU extensions) must preserve SEH `.pdata`, `dllimport` thunks, and `/GUARD:CF` metadata—making `lld-link` the safest fast-linker baseline over experimental forks.

## 6. Primary Citations

- [Windows PE/COFF Fast-Linking Strategy — forge-ci/reld#91 (Aug 26, 2026)](https://github.com/forge-ci/reld/issues/91)
- [Use `lld` by default on x64 MSVC Windows — rust-lang/rust#71520](https://github.com/rust-lang/rust/issues/71520)
- [Integrated Distributed ThinLTO (COFF LLD) — lld.llvm.org](https://lld.llvm.org/DTLTO.html)
