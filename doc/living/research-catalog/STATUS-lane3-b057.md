# Research Library Status Tracker — Lane 3 Batch `b057`

- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b057`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane3-b057`

| Slug                                                                                  | Category                                                  | Lane                      | Status           | Last Researched | Next Refresh | Related Items                                                                                                                                                                                | Issue / Tracking | Key Takeaways                                                                                                                                                                                                                                                                   | Gaps                                                             |
| ------------------------------------------------------------------------------------- | --------------------------------------------------------- | ------------------------- | ---------------- | --------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026` | Android Native Toolchains, C/Rust/Zig NDK & Debugging     | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24`    | `2027-06-24` | `android-ndk-r30-api37-and-build-id-symbolication-for-id-starter`, `android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026` | `Refs #20785`    | NDK `r30` (Sep 8, 2026, `clang-r574158c`, max API 37) fixed LTO exception segfaults (`#2073`), `-O3` ARM hangs (`#2215`), and LLDB last-APK-entry `.so` reads (`#2234`); `r29` added build-ID `ndk-stack` + `native-debug-symbols.zip`; `r31 Beta 1` landed Dec 2026            | `NDK r31` final changelog; `cargo-ndk` API 37 flag compatibility |
| `mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026`                    | Linkers, ELF Tooling & Build Performance                  | `languages-apps-runtimes` | `r2`             | `2026-12-24`    | `2027-06-24` | `mold-rust-rewrite-and-bolt-emit-relocs-linker-matrix-starter`, `wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026`           | `Refs #20785`    | `mold` is being rewritten from C++ to Rust (`2.42.1` likely final C++ release); Aug 2026 fixed a `mold --emit-relocs` wrong-symbol bug affecting BOLT; keep `rust-lld` for release/BOLT and `wild`/`mold` opt-in for dev                                                        | First stable Rust-rewritten `mold` benchmark vs. `wild 0.10`     |
| `google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026`                 | Portable SIMD, Runtime Dispatch & Performance Engineering | `languages-apps-runtimes` | `r2` (refreshed) | `2026-12-24`    | `2027-06-24` | `highway-140-vs-rust-pulp-microkernel-dispatch-audit-starter`, `google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026`                                                   | `Refs #20785`    | Highway `1.4.0` (Apr 2026, Apache-2.0/BSD-3-Clause) re-enabled SVE, added `i8mm`, `AVX10.2`, `RVV` dispatch groundwork, NUMA topology detection, `ThreadPool` autotuning, and 1.36× lower profiler overhead; keep pure-Rust `pulp` default unless C++ `VQSort`/`i8mm` is needed | Rust `std::simd` stabilization & `i8mm`/SVE intrinsic parity     |

## Starter Drafts Added in `lane3-b057`

- `android-ndk-r30-api37-and-build-id-symbolication-for-id-starter` (`r1`, refresh `2027-03-24`)
- `mold-rust-rewrite-and-bolt-emit-relocs-linker-matrix-starter` (`r1`, refresh `2027-03-24`)
- `highway-140-vs-rust-pulp-microkernel-dispatch-audit-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane3-b058+`

- `zig-017-release-blockers-self-hosted-backends-and-roc-migration-2026` (Zig `0.17` Dec 2026 devlog linker-thread & parentheses changes and Roc Zig-compiler impact)
- `abi-stable-c-plugins-dlopen-symbol-versioning-and-rust-dylib-2026` (ELF symbol versioning, `RTLD_LOCAL` isolation, and safe Rust/Zig C-ABI plugin boundaries)
- `rust-pgo-cs-pgo-and-propeller-vs-bolt-on-zen5-2026` (Context-sensitive PGO + Propeller vs. BOLT throughput and CI build-time trade-offs)
- `perfetto-and-ebpf-continuous-profiling-for-rust-fleet-daemons-2026` (Low-overhead frame-pointer vs. ORC/DWARF continuous profiling on Linux/Android)
