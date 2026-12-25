---
slug: ruffle-scanner-corpus-testing-and-tracy-harness-for-roc-arcade
title: "Building a ruffle_scanner-Style Cartridge Corpus Verifier & Tracy Profiling Harness for ROC Arcade"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026.md
---

# Building a `ruffle_scanner`-Style Cartridge Corpus Verifier & `Tracy` Profiling Harness for `ROC Arcade`

## Starter Summary

Applies [`Ruffle`'s `ruffle_scanner` CSV batch corpus tester, `Tracy` VM/frame profiling flags, and single-core Rust+Wasm lessons](ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026.md) to `ROC Arcade` (#28437).

## Key Questions for `r2` Promotion

1. **Catalog Smoke Scanner**: Build a headless CLI (`roc-arcade-scanner`) that loads every cartridge in the catalog, steps 60 frames, and emits a CSV pass/fail + frame-time report in CI.
2. **Unified `Tracy` Instrumentation**: Add optional `tracy` feature flags to trace host rendering and Wasm cartridge ticks side-by-side.

## Primary Citations

- [GitHub — `ruffle-rs/ruffle`](https://github.com/ruffle-rs/ruffle)
