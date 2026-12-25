---
slug: android-16kb-alignment-ci-check-for-id-mobile
title: "Adding Automated 16 KB ELF Alignment Checks (readelf -l / cargo-ndk) for id Android Builds"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - android-16kb-page-size-ndk-rust-zig-elf-alignment-2026.md
---

# Adding Automated `16 KB` ELF Alignment Checks (`readelf -l` / `cargo-ndk`) for `id` Android Builds

## Starter Summary

Operationalizes [Android `16 KB` page size enforcement findings](android-16kb-page-size-ndk-rust-zig-elf-alignment-2026.md) into a fast CI check verifying `PT_LOAD` alignment (`>= 0x4000`) on every `.so` inside Android APK/AAB artifacts.

## Key Questions for `r2` Promotion

1. **Nix + `NDK r27+` Pinning**: Confirm reproducible Nix Android NDK packaging with `cargo-ndk` and `-Wl,-z,max-page-size=16384`.
2. **Transitive `.so` Gate**: Fail CI immediately if any unpacked `.so` reports `Align < 0x4000` in `readelf -l`.

## Primary Citations

- [Medium (Ali Alacan) — Rust in Android, Part 2 (Nov 9, 2026)](https://medium.com/@ali.alacan/rust-in-android-part-2-one-click-builds-with-cargo-ndk-and-gradle-83a27042cf79)
