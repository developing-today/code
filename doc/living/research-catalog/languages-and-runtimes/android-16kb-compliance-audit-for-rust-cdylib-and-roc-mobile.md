---
slug: android-16kb-compliance-audit-for-rust-cdylib-and-roc-mobile
title: "Android 16 KB Page-Size Compliance Audit for Rust cdylib, UniFFI & Roc Mobile Builds"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - android-16kb-page-size-enforcement-ndk-r28-agp-851-and-allocator-rules-2026.md
---

# Android `16 KB` Page-Size Compliance Audit for Rust `cdylib`, `UniFFI` & `Roc` Mobile Builds

## Starter Summary

Establishes a pre-Feb 1, 2027 CI verification gate based on [Android's `16 KB` page-size rules (`NDK r28+`, `AGP 8.5.1+`, `sysconf(_SC_PAGESIZE)`)](android-16kb-page-size-enforcement-ndk-r28-agp-851-and-allocator-rules-2026.md) for any Rust/Roc Android artifacts.

## Key Questions for `r2` Promotion

1. **ELF & ZIP CI Check**: Add automated `readelf -l` (`LOAD` align `0x4000`) and `zipalign -c -P 16` checks to Android CI.
2. **Allocator Audit**: Verify `jemalloc`/`mimalloc`/Zig/Roc allocators query `sysconf(_SC_PAGESIZE)` on Android `arm64`.

## Primary Citations

- [Android Developers — Support `16 KB` Page Sizes (Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
