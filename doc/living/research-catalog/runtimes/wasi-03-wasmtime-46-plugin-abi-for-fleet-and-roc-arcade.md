---
slug: wasi-03-wasmtime-46-plugin-abi-for-fleet-and-roc-arcade
title: "Evaluating WASI 0.3 (Wasmtime 46 + wasip3) as a Portable Async Plugin ABI for Fleet & #28437 ROC Arcade"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - wasi-03-component-model-native-async-streams-futures-and-wasmtime-46-2026.md
---

# Evaluating `WASI 0.3` (`Wasmtime 46` + `wasip3`) as a Portable Async Plugin ABI for `Fleet` & `#28437` ROC Arcade

## Starter Summary

Evaluates [`WASI 0.3.0` (`Wasmtime 46+` + `wasip3`)](wasi-03-component-model-native-async-streams-futures-and-wasmtime-46-2026.md) as a sandboxed, cross-platform async plugin ABI replacing native C-ABI `DLL`s in `Fleet` and `#28437` ROC Arcade.

## Key Questions for `r2` Promotion

1. **Fuel + Async Interop**: Verify `Wasmtime 46` fuel metering behavior alongside Component Model Async `stream<T>`/`future<T>`.
2. **Guest Language Matrix**: Confirm `Roc 0.1.0` and Rust `wasip3` WIT codegen ergonomics.

## Primary Citations

- [Bytecode Alliance — `WASI 0.3` Launched (Jun 11, 2026)](https://bytecodealliance.org/articles/WASI-0.3)
