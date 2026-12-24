---
slug: android-16kb-elf-alignment-ci-gate-for-rust-and-roc-apps
title: "Implementing an Android 16 KB ELF Alignment CI Gate (llvm-readelf -lW) for Rust & Roc Apps"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md
---

# Implementing an Android `16 KB` ELF Alignment CI Gate (`llvm-readelf -lW`) for Rust & `Roc` Apps

## Starter Summary

Turns [`Android 16 KB` ELF alignment requirements (`NDK r28+`, `0x4000` `LOAD` segments, transitive `.so` APK scanning)](android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md) into an automated CI gate before Play Store submission.

## Key Questions for `r2` Promotion

1. **APK/AAB Scanner Script**: Unzip every `.so` under `lib/arm64-v8a` and `lib/x86_64` and fail CI if any `LOAD` alignment != `0x4000`.
2. **Unwind Policy**: Decide per-crate whether `panic = "unwind"` (for `UniFFI` `catch_unwind`) or `panic = "abort"` is required.

## Primary Citations

- [davthecoder — Android `16 KB` Page Size for Rust](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)
