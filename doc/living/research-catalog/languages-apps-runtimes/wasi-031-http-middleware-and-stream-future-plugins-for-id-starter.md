# WASI 0.3.1 HTTP Middleware & Stream-Future Plugins for id (Starter Draft)

- **Slug**: `wasi-031-http-middleware-and-stream-future-plugins-for-id-starter`
- **Category**: WebAssembly Component Model & Plugin Architecture
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [WASI 0.3.0 & 0.3.1 (June–August 2026): Completion-Based Component Model Async, HTTP Middleware Worlds & `map<K, V>`](./wasi-030-to-031-completion-async-streams-http-middleware-worlds-and-map-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Prototype a WASI `0.3.1` plugin boundary for `id` and `fleet`:

1. **`wasi:http/middleware` Composition**: Chain a Rust and JS/TS (`jco`) HTTP middleware component using native `async func` and `stream<u8>` bodies with `future` trailers.
2. **Migration Guardrails**: Audit `wasi:random` callers for `max-len` short-read looping and verify `map<K, V>` codegen parity across guest toolchains.
