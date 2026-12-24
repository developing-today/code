---
slug: wasi-03-wit-middleware-and-plugin-abi-for-launchpad-and-super
title: "Designing a WASI 0.3 WIT middleware & Plugin ABI for Launchpad and Super"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - wasi-03-and-031-jun-aug-2026-component-model-native-async-streams-futures-and-http-middleware-2026.md
---

# Designing a `WASI 0.3` `WIT` `middleware` & Plugin ABI for `Launchpad` and `Super`

## Starter Summary

Uses [`WASI 0.3.0`/`0.3.1` (`async func`, `stream<T>`, `future<T>`, `map<K, V>`, HTTP `middleware` world)](wasi-03-and-031-jun-aug-2026-component-model-native-async-streams-futures-and-http-middleware-2026.md) to replace fragile native `.so`/DLL plugins with sandboxed, cross-language `WIT` components.

## Key Questions for `r2` Promotion

1. **Runtime Support Matrix**: Verify `Wasmtime` `WASI 0.3.1` stability and `wit-bindgen` guest codegen for Rust, Zig, and Roc.
2. **Streaming Overhead**: Benchmark `stream<u8>` chunking throughput vs. native Rust traits for `Launchpad` HTTP middleware.

## Primary Citations

- [WASI Official Release Notes — `WASI 0.3`](https://wasi.dev/releases/wasi-p3)
