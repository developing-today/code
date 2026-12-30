---
slug: wasi-http-03-middleware-world-edge
title: "WASI 0.3 wasi:http service & middleware Worlds for Composable Edge Gateways"
category: protocols-standards
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - wasi-03-component-model-async-wasmtime-46-2026.md
---

# WASI `0.3` `wasi:http` `service` & `middleware` Worlds for Composable Edge Gateways

## Starter Summary

[WASI `0.3`](wasi-03-component-model-async-wasmtime-46-2026.md) replaces `wasi:http/proxy` with `service` and adds a dedicated **`middleware`** world that both imports and exports `handle: async func(request) -> result<response, error-code>` with `stream<u8>` bodies and `future` trailers.

## Key Questions for `r2` Promotion

1. **Chained AuthZ + Logging Middleware**: Prototype composing an OpenFGA/JWT auth middleware component in front of a Rust service component in Wasmtime `46`.
2. **Backpressure & Header Size Limits**: Verify streaming body backpressure and the new `header-error::size-exceeded` enforcement under large uploads.

## Primary Citations

- [WASI.dev — WASI 0.3 `wasi:http` Restructuring](https://wasi.dev/releases/wasi-p3)
