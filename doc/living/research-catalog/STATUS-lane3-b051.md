# Research Library Status — Lane 3 Batch 051 (`languages-apps-runtimes`)

- **Lane**: `research-library-lane3` (`languages-apps-runtimes`)
- **Batch**: `lane3-b051`
- **Bundle**: `research-library-lane3-b051-v1`
- **Base SHA**: `22f029489dbb1bb16c992f9177478552994835ab`
- **Completed At**: `2026-12-23`
- **Next Refresh Target**: `2027-06-23`
- **Tracking**: `Refs #20785`

## Completed Items in This Batch

| Slug | Type | Status | Last Researched | Next Refresh | Related | Key Takeaways | Gaps / Follow-Ups |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `wild-linker-and-libwild-2026` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [`Wild` & `libwild`](./languages-apps-runtimes/wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md), [Starter](./languages-apps-runtimes/starter-wild-linker-ci-and-dev-linking-eval-vs-rust-lld-and-mold-for-developing-today-2026.md), [Rust `1.90`–`1.92`](./languages-apps-runtimes/rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md) | Pure-Rust `wild-linker/wild` (Oct 2026) adds default Wasm linking (no Wasm DWARF yet), linker-plugin LTO, `libwild` in-memory linking, `--gdb-index`, GOT RELR packing, hugepages, and Linux kernel-module linker scripts. | Benchmark `wild` vs. `rust-lld` and `mold` on `developing-today/code` Linux builds. |
| `rust-195-to-1100-1-refresh` | Refresh (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [Rust `1.95`–`1.100.1`](./languages-apps-runtimes/rust-195-to-1100-1-2026-refresh-never-type-cargo-publish-age-c-variadics-algebraic-fp-and-parallel-frontend-2026.md), [Starter](./languages-apps-runtimes/starter-rust-1100-1-cargo-publish-age-unused-deps-and-c-variadics-for-id-and-fleet-2026.md), [Rust `1.90`–`1.92`](./languages-apps-runtimes/rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md) | `1.98` algebraic FP & `NumBuffer::format_into`; `1.99` `extern "C"` variadics, `Layout::for_value_raw`, `Box::into_non_null` guidance; `1.100.1` never type (`!`), Cargo `min-publish-age`, unused-dep warnings; parallel frontend & next-gen borrow checker on nightly. | Roll out Rust `1.100.1` + Cargo `min-publish-age` in `developing-today/code`. |
| `rndk-025-and-cargo-rapk-vs-cargo-ndk` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [`rndk` & `cargo-rapk`](./languages-apps-runtimes/rndk-025-and-cargo-rapk-vs-cargo-ndk-412-gradle-2025-2026-pure-rust-android-apk-packaging-tradeoffs-2026.md), [Starter](./languages-apps-runtimes/starter-rndk-cargo-rapk-prototype-vs-cargo-ndk-gradle-for-id-android-and-roc-arcade-2026.md), [NDK `r29` & `cargo-ndk`](./languages-apps-runtimes/android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md) | `rndk 0.25.1` + `cargo-rapk` enables Gradle-free Rust APK runs (`repose`, F-Droid), but 13 breaking releases and missing AAB/Jetpack integration keep `cargo-ndk 4.1.2` + Gradle mandatory for `id` Android Play Store shipping. | Test `cargo-rapk` on a minimal ROC Arcade Android prototype only. |

## Newly Queued Items for Next Lane 3 Batch (`lane3-b052`)
- **BLIS (`flame/blis`) & Apple Accelerate (`vDSP`/BNNS/AMX/SME) vs. OpenBLAS `0.3.33` & `faer 0.24.4` (`2026`)** — compare BLIS microkernel architecture and Apple Silicon SME/AMX dispatch for local ML/audio workloads.
- **UniFFI (`0.29`–`0.30+`, `2025`–`2026`) vs. Diplomat & `cbindgen` Refresh** — async Rust-to-Kotlin/Swift FFI, zero-copy buffer passing, and Android 16 KB `.so` packaging.
- **LLVM `21`–`22` (`2026`) & `BOLT` / `Propeller` Post-Link Binary Optimization for Rust/Zig** — evaluate PGO + BOLT throughput wins on `fleet` / `id` server binaries built via Nix.
