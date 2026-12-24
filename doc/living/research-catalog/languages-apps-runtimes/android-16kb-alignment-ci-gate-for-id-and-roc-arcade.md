---
slug: android-16kb-alignment-ci-gate-for-id-and-roc-arcade
title: "Implementing an Android 16 KB ELF/RELRO/zipalign CI Gate for id & ROC Arcade"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md
---

# Implementing an `Android` 16 KB ELF/`RELRO`/`zipalign` CI Gate for `id` & `ROC Arcade`

## Starter Summary

Applies [Android's 16 KB page-size enforcement (`NDK r28+`, `PT_LOAD` `2**14`, `GNU_RELRO`, `AGP 8.5.1+`)](android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md) to our Android native builds ahead of the February 1, 2027 hard Play cutoff.

## Key Questions for `r2` Promotion

1. **NDK Pin**: Pin `NDK r28+` in Nix/CI and verify every transitive `.so` passes `check_elf_alignment.sh` + `llvm-readelf` `GNU_RELRO`.
2. **Emulator Gate**: Add an automated 16 KB emulator smoke test (`getconf PAGE_SIZE == 16384`).

## Primary Citations

- [Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)
