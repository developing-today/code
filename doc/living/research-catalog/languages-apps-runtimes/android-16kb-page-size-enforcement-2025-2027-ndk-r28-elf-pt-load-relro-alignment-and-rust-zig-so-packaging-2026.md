---
slug: android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026
title: "Android 16 KB Page-Size Enforcement (Nov 2025 – Feb 2027): NDK r28+ Default Alignment, PT_LOAD/GNU_RELRO Verification, AGP 8.5.1+ Packaging & Rust/Zig .so Audits"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md
  - rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md
---

# `Android` 16 KB Page-Size Enforcement (Nov 2025 – Feb 2027): `NDK r28+` Default Alignment, `PT_LOAD`/`GNU_RELRO` Verification, `AGP 8.5.1+` Packaging & Rust/Zig `.so` Audits

## Summary

Google Play's **16 KB memory page-size compatibility requirement** for apps targeting Android 15+ (API 35+) on 64-bit devices (`arm64-v8a`, `x86_64`) rolled out beginning November 1, 2025, with Android's updated compatibility guide (Nov/Dec 2026) citing **February 1, 2027** as the hard block for updates lacking 16 KB compliance. Every native `.so` shared library compiled from Rust, Zig, C/C++, or Go must be **16 KB (`2**14`) ELF-aligned**, pass **`GNU_RELRO`** checks, and ship uncompressed with **`AGP 8.5.1+`** and 16 KB zip alignment.

## Architecture & Verification Mechanics

- **Toolchain Defaults**:
  - **`NDK r28+`**: Aligns ELF `PT_LOAD` segments to 16 KB (`0x4000`) by default.
  - **`NDK r27` and older**: Requires explicit linker flags `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`.
- **5-Step CI Verification Gate**:
  1. **AOSP Script**: Run `check_elf_alignment.sh` across every `.so` per ABI (`arm64-v8a`, `x86_64`).
  2. **`PT_LOAD` Alignment**: `llvm-objdump -p <lib.so>` must show `align 2**14` or higher on every `LOAD` line (`2**12`/`2**13` fails).
  3. **`GNU_RELRO` Safety**: Check via `llvm-readelf` that either no `GNU_RELRO` segment exists, its end is 16 KB aligned (`(VirtAddr + MemSiz) % 0x4000 == 0`), or no writable data follows in the same `LOAD` segment—otherwise apps **SIGSEGV** at load time on 16 KB devices.
  4. **APK/AAB Packaging**: Use **`AGP 8.5.1+`** with uncompressed `.so` files (AGP 8.3–8.5 can fail to install from Play bundles); verify `zipalign -v -c -P 16 4` and `bundletool dump config` (`PAGE_ALIGNMENT_16K`).
  5. **16 KB Emulator Boot**: Confirm `adb shell getconf PAGE_SIZE` returns `16384` and exercise native FFI + background paths with zero compatibility warnings.

## Design Trade-Offs & Failure Modes

- **Third-Party Prebuilt `.so` Blind Spot**: Even when your own Rust/Zig crates use NDK r28+, a single transitive prebuilt `.so` (audio, crypto, WebRTC, or OpenBLAS) compiled with NDK r26 silently fails Play validation.
- **Slight Binary Size Increase**: 16 KB segment padding adds minor kilobytes per `.so`, so collapsing multiple tiny Rust `cdylib`s into one unified FFI `.so` minimizes padding overhead.

## Cross-Platform, Wasm & Android Implications

- Directly governs any Android builds of **`id`**, **`ROC Arcade`**, or **`Super`** shipping Rust/Zig native libraries.

## Concrete Relevance to `developing-today/code`

- **Automated Alignment Gate**: Add an **[Android 16 KB ELF/`RELRO`/`zipalign` CI gate for `id` & `ROC Arcade` Android builds](android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Nov 1, 2025 initial rollout, Feb 1, 2027 update cutoff cited in Android's updated guide (Nov/Dec 2026), NDK r28 default alignment vs. r27 `-Wl,-z,max-page-size=16384`, `llvm-objdump -p` (`2**14`), `GNU_RELRO` SIGSEGV criteria, `AGP 8.5.1+` uncompressed `.so` requirement, `zipalign -v -c -P 16 4`, `PAGE_ALIGNMENT_16K`, and `getconf PAGE_SIZE` (`16384`) are verified directly from `developer.android.com/guide/practices/page-sizes` and `digitaldtech.com`.

## Primary Citations

- [Android Developers — Support 16 KB Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [DigitalDTech — 16 KB Page Size Verification Playbook (`NDK r28`, `GNU_RELRO`, `AGP 8.5.1+`, Feb 2027 Cutoff, Dec 1, 2026)](https://digitaldtech.com/blog/16-kb-page-size-vpn-apps/)
