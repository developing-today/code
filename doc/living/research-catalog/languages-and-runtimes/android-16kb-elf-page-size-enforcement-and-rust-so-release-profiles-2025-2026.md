---
slug: android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026
title: "Android 16 KB ELF Page Size Enforcement (Nov 2025 – 2026) & Rust .so Release Optimization (NDK r28+, llvm-readelf -lW & panic=abort vs. catch_unwind)"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - android-16kb-elf-alignment-ci-gate-for-rust-and-roc-apps.md
  - rust-190-to-193-sep-2025-to-jan-2026-default-lld-workspace-publish-musl-125-and-tls-global-allocators-2026.md
---

# Android `16 KB` ELF Page Size Enforcement (Nov 2025 – 2026) & Rust `.so` Release Optimization (`NDK r28+`, `llvm-readelf -lW` & `panic=abort` vs. `catch_unwind`)

## Summary

Since **November 1, 2025**, Google Play enforces **16 KB memory page alignment** on **every 64-bit native `.so` library (`arm64-v8a` and `x86_64`)**—including transitive third-party SDKs—in new apps and updates targeting Android 15+. Misaligned `4 KB` (`0x1000`) ELF `LOAD` segments fail immediately at `System.loadLibrary` on 16 KB devices. Upgrading to **`NDK r28+`** (or `r29`) and **`AGP 8.5.1+`** links `16 KB` (`0x4000` / `2**14`) by default, while Rust release builds must balance size flags (`lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, `panic = "abort"`) against FFI `catch_unwind` safety and unstripped `ndk-stack` symbol retention.

## Architecture & Evolution

- **Hardware Motivation & Trade-Off**:
  - `16 KB` pages let the CPU TLB cover `4x` more virtual memory per entry, reducing MMU page-table walks at the cost of higher internal fragmentation for tiny mappings (e.g., a `5 KB` region consumes `16 KB` instead of `8 KB`).
- **Toolchain & Verification Pipeline**:
  - **`NDK r28+` / `AGP 8.5.1+`**: Produce `16 KB`-aligned ELF `LOAD` segments by default. On `NDK r27` or older, pass `-Wl,-z,max-page-size=16384` via Rust `rustflags` for `aarch64-linux-android` and `x86_64-linux-android` (`armeabi-v7a` 32-bit is out of scope).
  - **Mandatory CI Verification**: Inspect every `.so` in the built APK/AAB (`zipinfo app-release.apk | grep '\.so$'`) via `llvm-readelf -lW` (confirm `0x4000` on every `LOAD` row) or `llvm-objdump -p | grep LOAD` (`align 2**14`), then smoke-test on an Android 15+ AVD with kernel page size `16384`.
- **Rust `.so` Size vs. FFI Crash Safety**:
  - Four Cargo release levers—`lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, and `panic = "abort"`—deliver most APK `.so` size reduction.
  - **Critical Trade-Off**: Setting `panic = "abort"` disables `std::panic::catch_unwind` firewalls across JNI/UniFFI boundaries (turning recoverable Rust panics into immediate process aborts).
  - **Symbol Retention**: Because `AGP` strips native libraries automatically when packaging APKs and Cargo (`1.77+`) strips debuginfo by default, explicitly keep unstripped Cargo symbols for `ndk-stack` crash symbolication while shipping the AGP-stripped binary.

## Design Trade-Offs & Failure Modes

- **Transitive SDK Surprise**: Analytics, SQLite, crypto, or ML AAR dependencies often bundle prebuilt `4 KB` `.so` files you didn't compile—always scan the _final packaged APK/AAB_, not just your own Cargo output!

## Cross-Platform, Wasm & Android Implications

- Directly governs Android builds for `id` mobile, `UniFFI` Rust/p2panda/Automerge bindings, `OpenBLAS` Android builds, and `ROC Arcade` (`Bevy`/`wgpu`) Android packages.

## Concrete Relevance to `developing-today/code`

- **Automated Release Gate**: Implement **[an Android `16 KB` ELF alignment CI gate (`llvm-readelf -lW` + APK scan) for Rust & `Roc` Android apps](android-16kb-elf-alignment-ci-gate-for-rust-and-roc-apps.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Nov 1, 2025 Google Play 16 KB enforcement for `arm64-v8a` & `x86_64` `.so` files (Android 15+), `NDK r28+` / `AGP 8.5.1+` defaults, `-Wl,-z,max-page-size=16384` fallback, `llvm-readelf -lW` (`0x4000` vs `0x1000`) / `llvm-objdump` (`2**14`) verification, and Rust `panic = "abort"` vs. `catch_unwind` + `ndk-stack` symbol retention trade-offs are verified from `davthecoder.com` (Oct 16, 2026) and `medium.com/@murataydindev` (Sep 11, 2025).

## Primary Citations

- [davthecoder — Android `16 KB` Page Size for Rust: Shrink Your `.so` Files (`NDK r28`, `llvm-readelf -lW`, `panic=abort`, Oct 16, 2026)](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)
- [Medium — `16 KB` Page Size in Android 15 (`AGP 8.5.1+`, `NDK r28+`, `llvm-objdump` & Emulator Checklist, Sep 11, 2025)](https://medium.com/@murataydindev/android-15-and-the-16-kb-page-size-what-developers-must-know-before-november-2025-36b7d22efa00)
