---
slug: zig-016-std-io-and-zig-cc-hermetic-cross-compile-in-nix
title: "Pinning Zig 0.16 (std.Io & zig cc) for Hermetic Cross-Compilation and Roc Builds in Nix"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - zig-015-to-016-2026-self-hosted-x86-64-backend-std-io-evented-type-resolution-and-zig-pkg-2026.md
---

# Pinning `Zig 0.16` (`std.Io` & `zig cc`) for Hermetic Cross-Compilation and `Roc` Builds in Nix

## Starter Summary

Evaluates [`Zig 0.16`'s self-hosted `x86_64` backend, `zig-pkg`, and `zig cc` hermetic cross-compiler](zig-015-to-016-2026-self-hosted-x86-64-backend-std-io-evented-type-resolution-and-zig-pkg-2026.md) inside `developing-today/code` Nix flakes and Cloudflare binary cache builds.

## Key Questions for `r2` Promotion

1. **Nix Cache Hygiene**: Map `zig-pkg` and global compressed cache paths into deterministic Nix FODs.
2. **Android `16 KB` Cross-Link**: Verify `zig cc -target aarch64-linux-android -Wl,-z,max-page-size=16384` output via `readelf -l`.

## Primary Citations

- [daily.dev — `Zig 0.16` New Features](https://daily.dev/blog/zig-0-16-new-features-release-date-developers-need-to-know/)
