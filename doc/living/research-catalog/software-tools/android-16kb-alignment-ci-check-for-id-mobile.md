---
slug: android-16kb-alignment-ci-check-for-id-mobile
title: "Adding Automated 16 KB ELF Alignment Checks (readelf -l / cargo-ndk) for id Android Builds"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-01"
related_items:
  - android-16kb-page-size-ndk-rust-zig-elf-alignment-2026.md
---

# Adding Automated `16 KB` ELF Alignment Checks (`readelf -l` / `cargo-ndk`) for `id` Android Builds

## 1. Overview & Enforcement Timeline

This operational design turns our [Android `16 KB` page-size research](android-16kb-page-size-ndk-rust-zig-elf-alignment-2026.md) into a deterministic, fail-fast CI guardrail for every Android APK and AAB produced in `developing-today/code`.

Modern Android 15+ devices ship `16 KB` kernel memory pages instead of `4 KB`. Any 64-bit shared library (`arm64-v8a` or `x86_64`) whose ELF `PT_LOAD` program headers are aligned to `0x1000` (`4096` bytes) instead of `>= 0x4000` (`16384` bytes) fails to map under `System.loadLibrary()` on a `16 KB` kernel (crashing on launch unless run in degraded backcompat mode). Per Android Developers documentation (updated December 9, 2026), **starting February 1, 2027, Google Play will block app updates targeting Android 15+ that lack `16 KB` page-size support**.

## 2. Build & Verification Mechanics

Achieving zero-surprise compliance requires controlling three distinct layers: **toolchain linking**, **ZIP packaging**, and **artifact-level CI inspection**.

| Layer                              | Requirement                                                                                                                                              | Concrete Configuration / Command                                                                                                                                                                                                                                                    |
| :--------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Native Linker (`NDK`)**          | `PT_LOAD` segment alignment `>= 0x4000` (`16384` bytes) and `GNU_RELRO` end (`VirtAddr + MemSiz`) `16 KB` aligned when sharing a writable `LOAD` segment | Use **Android NDK r28+** (16 KB aligned by default) or, on **NDK r27**, pass `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` via `RUSTFLAGS` / `CMakeLists.txt` / `Android.mk`.                                                                                          |
| **APK / AAB Packaging (`AGP`)**    | Uncompressed `.so` libraries inside the APK/AAB must sit on a `16 KB` ZIP boundary                                                                       | Upgrade to **Android Gradle Plugin (AGP) 8.5.1+** (or higher), which automatically aligns uncompressed native `.so` entries on 16 KB ZIP boundaries and strips release symbols while preserving unstripped outputs for `ndk-stack`.                                                 |
| **Rust Cross-Build (`cargo-ndk`)** | Fast local single-ABI dev builds + full 64-bit CI matrix (`arm64-v8a`, `x86_64`)                                                                         | Invoke `cargo-ndk` from Gradle/Nix with pinned NDK; scope `16 KB` alignment flags to `aarch64-linux-android` and `x86_64-linux-android` (`armeabi-v7a` is 32-bit and out of scope for Play's 64-bit `16 KB` requirement).                                                           |
| **Release Size Profile**           | Keep `16 KB`-aligned `.so` binaries compact without breaking crash symbolication                                                                         | Use `lto = "fat"`, `codegen-units = 1`, `opt-level = "z"` (with per-crate `opt-level = 3` overrides for hot DSP/codec cores), and keep unstripped `.so` copies for `ndk-stack`. Note: `panic = "abort"` shrinks size further at the cost of disabling `catch_unwind` FFI firewalls. |

### Automated CI Gate Design (`llvm-readelf` + `zipalign` / APK Audit)

Because Google Play enforces `16 KB` alignment on **every** 64-bit `.so` inside the final archive—including prebuilt third-party SDKs you did not compile—CI must audit the _packaged_ APK/AAB rather than trusting `cargo-ndk` flags alone:

1. **Unpack Final Artifact:** Extract `lib/arm64-v8a/*.so` and `lib/x86_64/*.so` (or `base/lib/<abi>/*.so` inside `.aab`) into a temporary CI directory.
2. **Verify Every `PT_LOAD` Alignment:** Run `llvm-readelf -lW <lib.so>` (or `readelf -lW <lib.so>`) and parse every `LOAD` program header row; fail the build immediately if the trailing `Align` column is `< 0x4000` (e.g., `0x1000`).
3. **Verify `GNU_RELRO` & ZIP Boundary:** Check `zipalign -c -P 16 -v 4 <app.apk>` (from Android Build Tools) so uncompressed `.so` files are confirmed `16 KB` ZIP-aligned, and verify `GNU_RELRO` end alignment when present.
4. **Record Structured Audit Report:** Emit a per-`.so` pass/fail table (`abi`, `soname`, `min_load_align`, `zip_aligned`, `stripped_bytes`) as a CI job artifact so regressions are immediately traceable to the offending crate or third-party SDK.

## 3. Trade-Offs & Failure Modes

### Common Pitfalls

- **Transitive SDK Blind Spot:** Even when `id`'s own Rust/Zig crates compile cleanly with NDK r28+, a single prebuilt `.so` pulled in by a Gradle dependency (analytics, crypto, SQLite, WebRTC, or `.NET` runtime) aligned to `0x1000` fails Play Console validation.
- **Hardcoded `4096` Page Constants at Runtime:** ELF alignment passes static checks, but native C/Rust/Zig code assuming `PAGE_SIZE == 4096` for `mmap()`, guard pages, or custom slab allocators will crash or waste memory on `16 KB` kernels. Always query `sysconf(_SC_PAGESIZE)` or `getpagesize()` dynamically, and pack allocations densely into active slabs so lightly used `16 KB` pages can drain and be reclaimed by the OS.
- **`panic = "abort"` vs. FFI Unwind Safety:** Enabling `panic = "abort"` shrinks `.so` size, but removes Rust's ability to catch panics with `std::panic::catch_unwind` at JNI boundaries—turning recoverable Rust panics into immediate process aborts.
- **ZIP Alignment vs. ELF Alignment Confusion:** Passing `llvm-readelf -lW` does _not_ guarantee `16 KB` ZIP alignment if an older AGP (`< 8.5.1`) or custom zip packer leaves uncompressed `.so` files aligned to `4 KB` inside the APK.

## 4. Cross-Platform, Wasm & Android Implications

- **Nix Reproducibility:** Pinning `android-ndk` (`r28+` preferred, or `r27` with explicit linker flags), `llvm-readelf`, and `zipalign` inside the repository's Nix flake guarantees that local developer shells and `Fleet` CI runners execute the exact same alignment verifier with zero host-SDK drift.
- **Runtime Verification Matrix:** Static `readelf` checks must be complemented by periodic smoke tests on a `16 KB` Android 15+ emulator image (or Pixel 8/8a/9 booted in `16 KB` developer mode) to catch runtime `mmap()`/`PAGE_SIZE` bugs that static ELF inspection cannot detect.
- **Wasm & Desktop Parity:** Desktop Linux/macOS/Windows and Wasm builds are unaffected by Android's `16 KB` ELF gate (though Apple Silicon macOS already uses `16 KB` pages natively, meaning `sysconf(_SC_PAGESIZE)` hygiene benefits both macOS and Android simultaneously).

## 5. Epistemic Classification

### Verified Facts

- Android Developers (`developer.android.com/guide/practices/page-sizes`, updated Dec 9, 2026) confirms: starting February 1, 2027, Google Play will block app updates targeting Android 15+ that do not support `16 KB` page sizes; NDK r28+ and AGP 8.5.1+ enable `16 KB` ELF and ZIP alignment by default; NDK r27 or lower requires `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`; `GNU_RELRO` end (`VirtAddr + MemSiz`) must be `16 KB` aligned when sharing a writable `LOAD` segment; and code must replace hardcoded `PAGE_SIZE` with `getpagesize()` or `sysconf(_SC_PAGESIZE)`.
- The requirement covers 64-bit ABIs (`arm64-v8a` and `x86_64`) across every `.so` inside the bundle, including third-party SDKs, and `llvm-readelf -lW` verifies `0x4000` (`16384`) `LOAD` segment alignment (`davthecoder.com`, Oct 16, 2026; `xenotixlabs.com`, Dec 16, 2026).

### Vendor / Author Claims

- `davthecoder.com` (Oct 16, 2026) reports that `lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, and `panic = "abort"` account for almost all Rust `.so` release size reduction, while recommending keeping unstripped `.so` files for `ndk-stack` symbolication.
- Ali Alacan (`medium.com/@ali.alacan`, Nov 9, 2026) recommends a Gradle + `cargo-ndk` setup compiling only the attached device ABI locally and all release ABIs in CI.

### Open Questions & Speculation

- Whether any transitive native library currently vendored or built inside `pkgs/id/` Android builds still links at `0x1000` until the automated `readelf -lW` CI check is wired into the actual build graph.
- Exact binary-size savings from `opt-level = "z"` + `lto = "fat"` on `id`'s Android `.so` (and whether any crypto/QUIC/audio hot crates require `opt-level = 3` overrides).

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id`:** Wire a fast shell/Python `16 KB` ELF + ZIP alignment check (`llvm-readelf -lW` + `zipalign -c -P 16 -v 4`) directly into `id` Android's Nix/Gradle CI pipeline so any misaligned Rust, Zig, C, or transitive SDK `.so` fails pre-merge before reaching Play Console.
- **`Roc`:** Any native Roc Android host/app artifacts linked for `aarch64-linux-android` must inherit NDK r28+ (or `-Wl,-z,max-page-size=16384`) and pass the same `readelf -lW` gate alongside `id`'s JNI libraries.
- **`Launchpad`:** When `Launchpad` builds or signs Android APKs/AABs for mobile distribution, running the alignment verifier as a mandatory pre-publish gate guarantees every shipped bundle complies with the Feb 1, 2027 Google Play enforcement cutoff.
- **`Super` & `Fleet`:** `Fleet` CI runners can cache the pinned Nix NDK r28+ toolchain in the Cloudflare Nix binary cache and publish per-build `.so` alignment & stripped-size telemetry to `Super` to catch binary bloat and alignment regressions early.

## 7. Primary Citations

- [Android Developers — Support `16 KB` Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [David Cruz Anaya (`davthecoder.com`) — Android `16 KB` Page Size for Rust: Shrink Your `.so` Files (Oct 16, 2026)](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)
- [Xenotix Labs — Google Play `16 KB` Page Size Deadline: Feb 1, 2027 (Dec 16, 2026)](https://www.xenotixlabs.com/blog/google-play-16-kb-page-size-deadline-what-app-owners-must-do/)
- [Medium (Ali Alacan) — Rust in Android, Part 2: `cargo-ndk` and Gradle (Nov 9, 2026)](https://medium.com/@ali.alacan/rust-in-android-part-2-one-click-builds-with-cargo-ndk-and-gradle-83a27042cf79)
- Internal Repository Cross-Link: [Android `16 KB` Page Size Enforcement Deep Dive](android-16kb-page-size-ndk-rust-zig-elf-alignment-2026.md)
