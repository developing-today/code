# Research Library Status — Lane 3 Batch 050 (`languages-apps-runtimes`)

- **Lane**: `research-library-lane3` (`languages-apps-runtimes`)
- **Batch**: `lane3-b050`
- **Bundle**: `research-library-lane3-b050-v1`
- **Base SHA**: `2f35cf19c8e6ef87fd96e83f519ccde7c6e199a0`
- **Completed At**: `2026-12-23`
- **Next Refresh Target**: `2027-06-23`
- **Tracking**: `Refs #20785`

## Completed Items in This Batch

| Slug | Type | Status | Last Researched | Next Refresh | Related | Key Takeaways | Gaps / Follow-Ups |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `snmalloc-070-to-076-and-snmalloc-rs` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [`snmalloc`](./languages-apps-runtimes/snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md), [Starter](./languages-apps-runtimes/starter-snmalloc-076-gwp-asan-and-16kb-page-allocator-eval-for-id-and-fleet-2026.md), [Rust Allocators](./languages-apps-runtimes/rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md) | `snmalloc 0.7.6` (`snmalloc-rs` 176K downloads) brings message-passing remote frees, ARM64 PAC free-list hardening, GWP-ASan secondary allocator hooks, C23 API, and CMake page-size configurability (avoid `0.7.0` wake-on-address bug). | Benchmark `snmalloc-rs 0.7.6` vs. `mimalloc v3` on Tokio/NATS `fleet` workloads. |
| `android-ndk-r28-to-r29-and-cargo-ndk-412` | New (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [NDK `r29` & `cargo-ndk`](./languages-apps-runtimes/android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md), [Starter](./languages-apps-runtimes/starter-ndk-r29-cargo-ndk-412-and-16kb-zram-allocator-audit-for-id-android-2026.md), [16 KB Baseline](./languages-apps-runtimes/android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md) | Hard Google Play 16 KB enforcement deadline is **Feb 1, 2027**; NDK `r29` ships `clang-r574158c` + API 37 sysroots + build-ID `ndk-stack`; Dec 2026 Android docs add 5 custom-allocator rules (dense-first slabs, zero-on-free for ZRAM); `cargo-ndk 4.1.2` + Gradle `Exec` streamlines Rust `jniLibs`. | Audit custom Rust/Zig buffer pools in `id` Android and wire `cargo ndk-test` in CI. |
| `zig-016-to-017-dev-refresh` | Refresh (`r2` + `r1`) | `completed` | `2026-12-23` | `2027-06-23` | [Zig `0.16`→`0.17`](./languages-apps-runtimes/zig-016-to-017-dev-2026-refresh-self-hosted-x86-64-backend-30ms-elf-linker-14ms-build-system-and-addtranslatec-2026.md), [Starter](./languages-apps-runtimes/starter-zig-017-self-hosted-x86-64-and-addtranslatec-migration-for-roc-platforms-2026.md), [Zig 0.16 Baseline](./languages-apps-runtimes/zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md) | Self-hosted `x86_64` (~5× debug speedup) + ~30 ms incremental ELF linker + 14.3 ms `zig build -h` + 13.5 MiB compiler binary; `@cImport` deprecated for `b.addTranslateC()`, `@Type` split into 8 builtins. | Track `0.17.0` release date and evented `std.Io` stability. |

## Newly Queued Items for Next Lane 3 Batch (`lane3-b051`)
- **Rust `1.92`–`1.95` (`2026`) Language, `rustc` Parallel Frontend & `lld` Default Linker Audit** — verify default `rust-lld` status, `rustc` compile-time wins, and ABI/edition changes for `id` and `fleet`.
- **OpenBLAS `0.3.30`–`0.3.33` vs. `BLIS` & Apple Accelerate (`2026`)** — AVX-512 / ARMv9 SME / SVE2 GEMM kernels, dynamic-dispatch DLL hygiene, and threading oversubscription vs. `faer 0.24.4`.
- **`rndk 0.25+` & `cargo-rapk` vs. `cargo-ndk 4.1.2` + Gradle** — evaluate pure-Rust Android packaging vs. standard Gradle + `cargo-ndk` for `id` Android and ROC Arcade.
