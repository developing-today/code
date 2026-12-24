# Research Library Status — Lane 3 Batch 015 (`languages-apps-runtimes`)

- **Series ID**: `research-library-lane3-b015-v1`
- **Date**: 2026-12-21
- **Tracking**: Refs #20785
- **Base Commit**: `6e795ff468d271d929370cff82a39ce47f266e6e`

## Batch 015 Deliverables (7 Files, 100% File-Disjoint)

### Deep Research (`r2`)

1. `doc/living/research-catalog/software-tools/zig-cross-compilation-abi-hermetic-toolchains.md` — `zig cc` & `cargo-zigbuild` versioned `glibc` stubs, `musl` static builds, macOS deployment target drift (`Zig 0.16` vs. `rustc`), and `bindgen` / `libc++ 19` alignment.
2. `doc/living/research-catalog/software-tools/openblas-blis-faer-simd-gemm-dispatch.md` — OpenBLAS `DYNAMIC_ARCH`/`OPENBLAS_NUM_THREADS`/`NUM_BUFFERS` traps, netlib LAPACK bandwidth limits, and 2026 pure-Rust `faer 0.24` (x86-only fast GEMM, moved to Codeberg) vs. `gemmkit` (`aarch64 NEON` + `wasm32 simd128`).
3. `doc/living/research-catalog/topics-concepts/android-16kb-page-size-ndk-elf-alignment.md` — Android 15+ 16 KB page sizes, Google Play's February 1, 2027 enforcement deadline, NDK r28+ / AGP 8.5.1+ defaults, `-Wl,-z,max-page-size=16384`, and 4 native allocator/pool design rules.

### Newly Queued Starter Drafts (`r1`)

4. `doc/living/research-catalog/software-tools/cargo-zigbuild-nix-cross-compilation.md` — Pure Nix + `cargo-zigbuild` cache isolation and cross-language ThinLTO.
5. `doc/living/research-catalog/software-tools/faer-rust-linear-algebra-simd.md` — `faer` + `gemmkit` + `pulp` benchmarks across x86_64, ARM64 NEON, and `wasm32 simd128`.
6. `doc/living/research-catalog/topics-concepts/elf-symbol-versioning-soname-dlopen-abi.md` — ELF symbol visibility, version scripts, `RTLD_LOCAL`/`RTLD_DEEPBIND`, and `abidiff` CI gates.

### Tracker

7. `doc/living/research-catalog/STATUS-lane3-b015.md` — This batch status tracker.

## Next Queue Candidates (Lane 3 Batch 016+)

- Promote `cargo-zigbuild-nix-cross-compilation.md`, `faer-rust-linear-algebra-simd.md`, and `elf-symbol-versioning-soname-dlopen-abi.md` from `r1` → `r2`.
- Deep-dive Roc's Zig compiler rewrite progress (LLVM vs. custom x86_64/aarch64/wasm dev backends) and Linux `io_uring` + `perf` / `samply` profiling workflows.
