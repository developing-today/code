---
slug: android-16kb-elf-alignment-ci-gate-for-rust-and-roc-apps
title: "Implementing an Android 16 KB ELF Alignment CI Gate (llvm-readelf -lW) for Rust & Roc Apps"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-01"
related_items:
  - android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md
---

# Implementing an Android `16 KB` ELF Alignment CI Gate (`llvm-readelf -lW`) for Rust & `Roc` Apps

## 1. Overview & Gate Scope

This engineering specification translates our [`Android 16 KB` ELF page-size & release-profile research](android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md) into a concrete, language-agnostic CI gate covering **both Rust (`cdylib`) and Roc native shared libraries** packaged into Android APKs and AABs.

Starting **February 1, 2027**, Google Play will block updates for apps targeting Android 15+ unless every 64-bit native library (`arm64-v8a` and `x86_64`) inside the bundle supports `16 KB` memory page sizes (`PT_LOAD` alignment `>= 0x4000`, `16 KB` `GNU_RELRO` end alignment when sharing a writable `LOAD` segment, and `16 KB` ZIP alignment for uncompressed `.so` entries). Because a single unaligned third-party `.so` or mislinked Roc platform object causes `System.loadLibrary()` to crash on `16 KB` devices, the gate must inspect the **final packaged artifact** rather than individual compiler flags.

## 2. Architecture & Mechanics of the CI Gate

### 2.1 Four-Stage Artifact Verification Pipeline

1. **Extract All 64-Bit Shared Objects:** Unzip the built `.apk` (`lib/arm64-v8a/*.so`, `lib/x86_64/*.so`) or `.aab` (`base/lib/arm64-v8a/*.so`, `base/lib/x86_64/*.so`, plus any feature-module `lib/` directories). Ignore 32-bit `armeabi-v7a` for the `16 KB` ELF check since Google Play's `16 KB` mandate applies strictly to 64-bit ABIs.
2. **ELF `PT_LOAD` Program-Header Audit (`llvm-readelf -lW`):** Run `llvm-readelf -lW <file.so>` on every extracted `.so`. Inspect the trailing `Align` column of every `LOAD` row:
   - `0x4000` (`16384`) or `0x10000` (`65536`) -> **PASS**.
   - `0x1000` (`4096`) or any value `< 0x4000` -> **FAIL CI immediately**, printing the offending ABI and `.so` filename.
3. **`GNU_RELRO` & ZIP Boundary Check:** Confirm `GNU_RELRO` end address (`VirtAddr + MemSiz`) is `0x4000`-aligned when sharing a writable `LOAD` segment, and run `zipalign -c -P 16 -v 4 <artifact.apk>` (enabled automatically when packaging with `AGP 8.5.1+`) to verify `16 KB` uncompressed ZIP alignment.
4. **Release-Profile & Symbolication Check:** Confirm the packaged `.so` is stripped (measuring actual download bytes) while verifying an unstripped debug copy is archived in CI artifacts for `ndk-stack` symbolication.

### 2.2 Unwind Policy Matrix (`panic = "unwind"` vs. `panic = "abort"`)

Choosing the Cargo release panic strategy directly trades off binary size against FFI boundary safety:

| Policy                 | Binary Size Impact                                                                                | FFI / JNI / `UniFFI` Safety                                                                                                                                      | Recommended Scope                                                                                                     |
| :--------------------- | :------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| **`panic = "unwind"`** | Larger `.so` (retains `.eh_frame` / unwind tables)                                                | Supports `std::panic::catch_unwind` firewalls at JNI / `UniFFI` boundaries so Rust panics convert into Java/Kotlin exceptions instead of killing the JVM process | **Default for `id` JNI / `UniFFI` crates** where recoverable error propagation across Kotlin/Java boundaries matters  |
| **`panic = "abort"`**  | Significant `.so` reduction (combines with `lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`) | Disables `catch_unwind`; any panic immediately aborts the native process                                                                                         | **Leaf / isolated native workers or pure-native `GameActivity` apps** with no Kotlin `catch_unwind` recovery contract |

### 2.3 Per-Crate Optimization Overrides

When optimizing Rust `.so` binaries for mobile download budgets (`lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`), preserve throughput in hot DSP, audio, crypto, or physics crates using Cargo per-package profile overrides (`[profile.release.package.<hot-crate>] opt-level = 3`) so boundary glue shrinks without regressing frame time.

## 3. Trade-Offs & Failure Modes

- **Roc Linker Flag Omission:** Even when Rust crates link through `NDK r28+` (`16 KB` default), a Roc native platform/app compiled separately with an older linker or custom LLVM invocation can silently emit `0x1000` `PT_LOAD` segments unless explicitly linked with `NDK r28+` or `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`.
- **Silent Third-Party SDK Regressions:** Updating an analytics, SQLite, crypto, or media Gradle dependency can reintroduce a `4 KB`-aligned prebuilt `.so`. Running the gate on the final APK/AAB catches transitive regressions on the exact PR that introduced them.
- **False Sense of Security from Static Checks Alone:** `llvm-readelf -lW` proves ELF header alignment, not runtime `PAGE_SIZE` safety. Native Rust/C/Roc code that hardcodes `4096` for `mmap()` or custom allocators must be audited and tested on a `16 KB` Android 15+ emulator image or Pixel 8/9 in `16 KB` developer mode.
- **Lost Crash Stack Traces:** Cargo strips debuginfo from release builds by default since Rust 1.77, and AGP strips packaged `.so` files. Without explicitly emitting debuginfo in the Cargo release profile and archiving the pre-AGP `.so` before stripping, production crash reports become un-symbolicable.

## 4. Cross-Platform, Wasm & Android Implications

- **Android (`arm64-v8a` & `x86_64`):** Mandatory pre-merge gate for every Android APK/AAB before Google Play's February 1, 2027 enforcement cutoff.
- **Wasm (`wasm32`):** Unaffected by ELF `PT_LOAD` alignment (Wasm linear memory uses 64 KB pages by specification), so the gate runs strictly on Android target jobs.
- **Nix CI Portability:** Sourcing `llvm-readelf` (from `llvmPackages.bintools` or NDK `r28+`) and `zipalign` (from pinned Android Build Tools) via Nix ensures the exact same gate script runs locally (`nix run .#check-android-16kb`) and in `Fleet` CI.

## 5. Epistemic Classification

### Verified Facts

- Android Developers (`developer.android.com/guide/practices/page-sizes`, updated Dec 9, 2026) confirms the February 1, 2027 Google Play update enforcement date for apps targeting Android 15+, `NDK r28+` default `16 KB` ELF alignment, `AGP 8.5.1+` default `16 KB` ZIP alignment, `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` for `NDK r27` or lower, `GNU_RELRO` end alignment, and `getpagesize()` / `sysconf(_SC_PAGESIZE)` runtime requirements.
- `davthecoder.com` (Oct 16, 2026) documents verifying `0x4000` `LOAD` alignment via `llvm-readelf -lW`, scoping flags to `arm64-v8a` and `x86_64`, the four release size levers (`lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, `panic = "abort"`), the trade-off between `panic = "abort"` and `catch_unwind` FFI firewalls, per-package `opt-level = 3` overrides for hot cores, and keeping unstripped Cargo `.so` files for `ndk-stack` while measuring AGP-stripped binaries.

### Vendor / Author Claims

- `davthecoder.com` reports that `lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, and `panic = "abort"` drive the vast majority of Rust `.so` binary size reduction on Android.

### Open Questions & Speculation

- Whether `id`'s JNI/UniFFI boundary requires `panic = "unwind"` globally across the Android workspace, or if `id` can split into an `abort`-compiled native game/rendering `.so` and a thin `unwind`-safe JNI wrapper.
- Exact byte delta between `opt-level = "z"` and `opt-level = 3` for `ROC Arcade` native Android `.so` builds once wired into `cargo-ndk`.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id`:** Add a fast `check-android-16kb` CI script using `llvm-readelf -lW` + `zipalign -c -P 16 -v 4` on every `id` Android APK/AAB, and default `id`'s JNI/UniFFI boundary crate to `panic = "unwind"` so panics never abruptly crash the Android JVM without diagnostics.
- **`Roc`:** Ensure every Roc Android platform/app `.so` passes through the same `llvm-readelf -lW` gate so Roc's linker pipeline never silently regresses to `0x1000` alignment.
- **`Launchpad`:** Make `16 KB` ELF + ZIP verification a blocking pre-publish check before `Launchpad` signs or promotes any Android release artifact.
- **`Super` & `Fleet`:** Run the `16 KB` gate on `Fleet` CI runners using Nix-pinned `llvm-readelf` and surface per-ABI `.so` stripped sizes and alignment status to `Super`.

## 7. Primary Citations

- [David Cruz Anaya (`davthecoder.com`) — Android `16 KB` Page Size for Rust: Shrink Your `.so` Files (Oct 16, 2026)](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)
- [Android Developers — Support `16 KB` Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [Xenotix Labs — Google Play `16 KB` Page Size Deadline: Feb 1, 2027 (Dec 16, 2026)](https://www.xenotixlabs.com/blog/google-play-16-kb-page-size-deadline-what-app-owners-must-do/)
- Internal Repository Cross-Link: [`Android 16 KB` ELF Page-Size Enforcement & Rust `.so` Release Profiles](android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md)
