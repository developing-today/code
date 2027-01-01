# WASI 0.3.0 & 0.3.1 (June–August 2026): Completion-Based Component Model Async, HTTP Middleware Worlds & `map<K, V>`

- **Slug**: `wasi-030-to-031-completion-async-streams-http-middleware-worlds-and-map-2026`
- **Category**: WebAssembly, Component Model & Plugin ABIs
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [WASI 0.3.1 HTTP Middleware & Stream-Future Plugins for id Starter](./wasi-031-http-middleware-and-stream-future-plugins-for-id-starter.md)
  - [Wasmtime Component Model, WASI 0.3 Async & jco (2026 Refresh)](./wasmtime-component-model-wasi-03-async-and-jco-2026-refresh.md)
  - [WASI 0.3 Completion Async & WASIp3 Plugin ABI Starter](./wasi-03-completion-async-and-wasip3-plugin-abi-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

On **June 11, 2026**, the WASI Subgroup ratified and shipped **WASI `0.3.0`** (outside the regular two-month release train), followed by **WASI `0.3.1`** on **August 11, 2026** adding Component Model **`map<K, V>`** plus `implements` and `external-id` annotations ([WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3), [WASI 0.3 Launched — Bytecode Alliance](https://bytecodealliance.org/articles/WASI-0.3), [WASI Roadmap](https://wasi.dev/roadmap)). WASI `0.3` moves concurrency out of WASI `0.2`'s pollable `wasi:io` library and directly into the **Component Model Canonical ABI** via first-class `async func`, `stream<T>`, and `future<T>`—shifting WebAssembly components to a **completion-based async model** (analogous to Linux `io_uring` and Windows IOCP/IoRing) with runtime-driven scheduling across arbitrary component chains (`A -> B -> Host`).

## 2. Breaking & Structural Changes from WASI 0.2 to 0.3.0 / 0.3.1

| Area                            | WASI `0.2` Pattern                                                                                                            | WASI `0.3.0` / `0.3.1` Design                                                                                                                                                                                                                                                                            |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Async Model**                 | Readiness-based `wasi:io` `pollable` + 3-step `start-*` / `finish-*` / `subscribe` dance                                      | **Completion-based** canonical ABI `async func`, owned non-borrowable `stream<T>` & `future<T>` handles; runtime drives scheduling across component boundaries ([Bytecode Alliance WASI 0.3](https://bytecodealliance.org/articles/WASI-0.3))                                                            |
| **Read & Write Idioms**         | `read-via-stream` returned `result<input-stream, error-code>`; writes returned an `output-stream` to push into                | **Stream-plus-future reads** (`tuple<stream<u8>, future<result<_, error-code>>>`) solve stream-close error reporting; **write direction flipped**—caller passes `stream<u8>` and receives `future<result>` ([WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3))                                 |
| **`wasi:http`**                 | 8 separate resources (`incoming-*`/`outgoing-*` request/response/body, `future-trailers`, `response-outparam`); `proxy` world | Unified **`request`** & **`response`** resources with `stream<u8>` bodies + future trailers; `proxy` replaced by **`service`** plus new **`middleware`** world (imports & exports `handler`); new `header-error::size-exceeded` ([WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3))            |
| **`wasi:sockets`**              | 7 interfaces + explicit `network` resource                                                                                    | Consolidated into **2 interfaces** (`types` with `tcp-socket`/`udp-socket` + `ip-name-lookup`); `network` resource removed (granted at world level); TCP listen returns a stream of sockets; new `connection-broken` (POSIX `EPIPE`) error ([WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3)) |
| **`wasi:cli` & `wasi:random`**  | Synchronous `run`; `get-random-bytes(len)`                                                                                    | `run` is now `async`; `exit-with-code(status-code: u8)` promoted to stable 0.3; `wasi:random` renames `len` -> **`max-len`** (may return fewer bytes; callers must loop) ([WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3))                                                                   |
| **WASI `0.3.1` (Aug 11, 2026)** | Baseline 0.3.0 async primitives only                                                                                          | Adopts Component Model **`map<K, V>`**, `implements`, and `external-id` annotations ([WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3))                                                                                                                                                        |

## 3. Design Trade-Offs & Failure Modes

- **Ownership Without Borrowing**: `stream<T>` and `future<T>` are owned handles whose ownership transfers across component boundaries and **cannot be borrowed**—simplifying cross-component lifetime safety at the cost of requiring explicit handle passing in guest bindings.
- **Short-Read Randomness Bug Class**: Renaming `wasi:random`'s parameter to `max-len` introduces a subtle migration footgun: legacy code assuming exact-length fills will silently read truncated entropy unless updated to loop until the requested byte count is filled ([WASI 0.3 Release Notes](https://wasi.dev/releases/wasi-p3)).
- **Ecosystem Lag Behind Ratified Spec**: Although WASI `0.3.0` is ratified with forward-compatibility guarantees ("programs you compile for it today are guaranteed to keep working in the future"), guest toolchains, JS/browser shims (`jco`), and host runtimes are still rolling out full `0.3.1` (`map<K, V>`) parity ahead of WASI `1.0`.

## 4. Cross-Platform, Browser & Android Implications

- **Zero-Glue Language Async**: Moving `async`, `stream<T>`, and `future<T>` into the canonical ABI lets Rust (`async fn` / `futures::Stream`), JavaScript (`Promise` / `AsyncIterable`), and Zig (`std.Io`) bind to the exact same component interface without custom `pollable` adapters.
- **Composable HTTP Middleware**: The new `wasi:http/middleware` world makes it trivial to chain auth, rate-limiting, or logging components written in different languages inside edge runtimes or local `id` proxies.

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet` & Roc)

- **Plugin ABI Target for `id` & `fleet`**: Target **WASI `0.3.0`/`0.3.1`** (`wasi:http/middleware`, stream-plus-future I/O) for new sandboxed plugins and HTTP middleware rather than investing in WASI `0.2`'s deprecated `wasi:io/poll` boilerplate.
- **Roc Host & Wasm Playground**: Roc's Wasm/host ABI experiments can map effectful streaming I/O cleanly onto WASI `0.3`'s completion-based `stream<T>` + `future<T>` pair without building a custom readiness poll loop.

## 6. Verification & Epistemic Notes

- **Verified Facts**: WASI `0.3.0` ratification/release date (**June 11, 2026**), WASI `0.3.1` release date (**August 11, 2026**), completion-based `stream<T>`/`future<T>`/`async func` semantics, stream-plus-future read pattern, write direction flip, `wasi:http` resource consolidation + `service`/`middleware` worlds + `header-error::size-exceeded`, `wasi:sockets` 7->2 consolidation + `connection-broken` (`EPIPE`), `wasi:cli` async `run` + `exit-with-code`, `wasi:random` `max-len` short-read semantics, and `0.3.1` `map<K, V>`/`implements`/`external-id` additions are verified directly from `wasi.dev` and `bytecodealliance.org`.

## Living Roc Host ABI Cross-Reference

WASI 0.3 async streams and middleware worlds evaluated alongside `id` Wasm hosts under `pkgs/id/` complement the living Roc host ABI contracts audited at `1b437278650f`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
