---
slug: wasi-03-wasmtime-46-middleware-plugins-for-launchpad-and-super
title: "Designing WASI 0.3 (Wasmtime 46+) Async Middleware Plugins for Launchpad & Super"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - wasi-03-and-031-jun-to-aug-2026-component-model-native-async-streams-futures-middleware-world-and-wasmtime-46-2026.md
---

# Designing `WASI 0.3` (`Wasmtime 46+`) Async `middleware` Plugins for `Launchpad` & `Super`

## Starter Summary

Applies [`WASI 0.3` / `0.3.1` native async `stream<T>`/`future<T>` and the `wasi:http` `middleware` world in `Wasmtime 46+`](wasi-03-and-031-jun-to-aug-2026-component-model-native-async-streams-futures-middleware-world-and-wasmtime-46-2026.md) to sandboxed HTTP/auth/transform plugins in `Launchpad` & `Super`.

## Key Questions for `r2` Promotion

1. **Latency Overhead**: Benchmark `Wasmtime 46` `wasi:http/middleware` request-chaining latency vs. native Rust Tower middleware.
2. **Fuel & Memory Caps**: Enforce per-request Wasmtime fuel + linear-memory limits for untrusted user plugins.

## Primary Citations

- [WASI Official — `WASI 0.3` Release Specification](https://wasi.dev/releases/wasi-p3)
