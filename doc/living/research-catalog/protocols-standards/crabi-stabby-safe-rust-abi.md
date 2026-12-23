---
slug: crabi-stabby-safe-rust-abi
title: "crABI, stabby, and abi_stable: Safe-Language Stable ABI Designs for Dynamic Plugins"
category: protocols-standards
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ../software-tools/rust-zig-roc-stable-abi-dll-boundaries.md
  - wasi-preview2-component-model.md
---

# `crABI`, `stabby`, and `abi_stable`: Safe-Language Stable ABI Designs for Dynamic Plugins

## Starter Summary

Because Rust keeps `extern "Rust"` intentionally unstable, native Rust-to-Rust `dlopen` plugins rely today on **`stabby`** or **`abi_stable`**, while the **`crABI`** research project (Mara Bos & Jonathan Dönszelman) investigates an opt-in safe-language ABI supporting richer types (slices, tagged unions, explicit ownership) without constraining `extern "Rust"` optimizations. See [DLL Dynamic Linking & Stable ABI Boundaries](../software-tools/rust-zig-roc-stable-abi-dll-boundaries.md).

## Key Questions for `r2` Promotion

1. **Layout & Niche Encoding**: How does `stabby` compute deterministic niche-optimized layouts across compiler versions, and where does it differ from `abi_stable`'s runtime layout-checking reflection?
2. **Cross-Language Interop**: Could `crABI` serve as a shared ABI between Rust, Zig, and Roc hosts, or will `extern "C"` + [WASI Preview 2 WIT](wasi-preview2-component-model.md) remain dominant?
3. **Maintenance & Version Skew**: How cleanly do `stabby` / `abi_stable` handle semantic version skew and error propagation across separately compiled plugins in long-lived daemons?

## Primary Citations

- [Status of the Rust ABI & crABI Discussion](https://www.reddit.com/r/rust/comments/1hnblpt/status_of_the_rust_abi_and_what_is_going_to/)
- [Rust Dynamic Linking (`stabby`, `abi_stable`, `crABI`) Discussion](https://news.ycombinator.com/item?id=44925466)
