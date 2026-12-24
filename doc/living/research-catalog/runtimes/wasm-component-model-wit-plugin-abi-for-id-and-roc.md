---
slug: wasm-component-model-wit-plugin-abi-for-id-and-roc
title: "Evaluating Wasm Component Model (WIT + resource Handles) for id & #28437 ROC Arcade Plugins"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - rust-plugin-abi-wasm-component-model-wit-vs-stabby-abi-stable-2026.md
---

# Evaluating `Wasm Component Model` (`WIT` + `resource` Handles) for `id` & `#28437` ROC Arcade Plugins

## Starter Summary

Explores using [`Wasm Component Model` (`WIT` worlds + opaque `resource` handles)](rust-plugin-abi-wasm-component-model-wit-vs-stabby-abi-stable-2026.md) as a sandboxed, cross-language plugin boundary across `id`, `Super`, and `#28437` ROC Arcade.

## Key Questions for `r2` Promotion

1. **Per-Frame Overhead**: Measure `wasmtime` Canonical ABI call latency for 60 Hz frame/input ticks using opaque `resource` handles vs. linear-memory buffers.
2. **Browser Compatibility**: Evaluate `jco` bundle size and overhead vs. direct `wasm-bindgen` bridges.

## Primary Citations

- [arXiv `2610.38682` — `Splicer` WebAssembly Component Tooling (Oct 28, 2026)](https://arxiv.org/html/2610.38682)
