---
slug: android-16kb-page-alignment-ci-gate-for-rust-and-sdl3
title: "Adding an Android 15/16 16 KB ELF LOAD Alignment CI Gate for Rust cdylib & SDL3 APKs"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - android-15-16-16kb-page-size-elf-alignment-and-dlopen-abi-traps-2026.md
---

# Adding an `Android 15`/`16` `16 KB` ELF `LOAD` Alignment CI Gate for Rust `cdylib` & `SDL3` APKs

## Starter Summary

Designs an automated CI check enforcing [`16 KB` ELF `LOAD` alignment (`-Wl,-z,max-page-size=16384`) and APK zip alignment](android-15-16-16kb-page-size-elf-alignment-and-dlopen-abi-traps-2026.md) for all Android `.so` artifacts.

## Key Questions for `r2` Promotion

1. **CI Check Script**: Verify `llvm-readelf -l` `Align >= 0x4000` on every `.so` inside built APKs/AABs.
2. **Transitive `.so` Audit**: Confirm `SDL3` and Rust `cdylib` targets inherit the linker flag uniformly.

## Primary Citations

- [PyJNIus `1.8.0` Docs — Android `16 KB` Page Alignment](https://pyjnius.readthedocs.io/en/latest/android-wheel.html)
