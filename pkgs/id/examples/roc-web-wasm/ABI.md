# `roc-web-wasm` ABI v1

Every module built against `pkgs/id/examples/roc-web-wasm/platform.roc` is an
**import-free `wasm32` module** (no WASI, no JS host imports; instantiates with
`WebAssembly.instantiate(bytes, {})`) that exports linear `memory` and the
following `web_*` symbols (implemented in `host/src/host.zig`, declared in
`platform.roc`'s `wasm32.exports` list, and consumed by `web/runtime.mjs`):

| Export            | Zig Signature                                                         | Wasm32 Wire Signature         | Required | Description                                                                                                                            |
| :---------------- | :-------------------------------------------------------------------- | :---------------------------- | :------- | :------------------------------------------------------------------------------------------------------------------------------------- |
| `web_abi_version` | `() -> u32`                                                           | `() -> i32`                   | Yes      | Returns `1`. Checked by `web/runtime.mjs` during instantiation.                                                                        |
| `web_alloc`       | `(len: usize) -> usize`                                               | `(i32) -> i32`                | Yes      | Allocate `len` bytes in guest linear memory for input transfer; traps on OOM (`catch @trap()`, never returns `0`).                     |
| `web_free`        | `(ptr: usize, len: usize) -> ()`                                      | `(i32, i32) -> ()`            | Yes      | Free a buffer allocated with `web_alloc`.                                                                                              |
| `web_init`        | `(seed: u64) -> usize`                                                | `(i64) -> i32`                | Yes      | Call `program.init(seed)` and return an opaque boxed `Model` pointer.                                                                  |
| `web_update`      | `(model: usize, participant: usize, ptr: usize, len: usize) -> usize` | `(i32, i32, i32, i32) -> i32` | Yes      | Widens `participant` via `@intCast` to Roc `U64`, decodes UTF-8 `[ptr..ptr+len]`, calls `program.update`, returns new `Model` pointer. |
| `web_view`        | `(model: usize) -> usize`                                             | `(i32) -> i32`                | Yes      | Call `program.view(model)`; returns UTF-8 byte pointer, length in `web_out_len()`.                                                     |
| `web_layout`      | `(model: usize, width: u64, height: u64) -> usize`                    | `(i32, i64, i64) -> i32`      | Yes      | Call `program.layout(model, width, height)`; returns UTF-8 byte pointer, length in `web_out_len()`.                                    |
| `web_records`     | `(model: usize) -> usize`                                             | `(i32) -> i32`                | Yes      | Call `program.records(model)`; returns JSON UTF-8 byte pointer, length in `web_out_len()`.                                             |
| `web_wants`       | `(model: usize) -> usize`                                             | `(i32) -> i32`                | Yes      | Call `program.wants(model)`; returns capability-wants JSON pointer, length in `web_out_len()`.                                         |
| `web_snapshot`    | `(model: usize) -> usize`                                             | `(i32) -> i32`                | Yes      | Call `program.snapshot(model)`; returns snapshot UTF-8 pointer, length in `web_out_len()`.                                             |
| `web_restore`     | `(ptr: usize, len: usize) -> usize`                                   | `(i32, i32) -> i32`           | Yes      | Call `program.restore(text)` and return a fresh boxed `Model` pointer without consuming any previous handle.                           |
| `web_out_len`     | `() -> usize`                                                         | `() -> i32`                   | Yes      | Byte length of the most recent projection (`view`, `layout`, `records`, `wants`, `snapshot`).                                          |
| `web_error_ptr`   | `() -> usize`                                                         | `() -> i32`                   | Optional | Pointer to the static `[4096]u8` diagnostic buffer populated by `roc_crashed` before trapping.                                         |
| `web_error_len`   | `() -> usize`                                                         | `() -> i32`                   | Optional | Valid byte length in the crash diagnostic buffer (`@min(len, 4096)`, non-NUL-terminated).                                              |

`web/runtime.mjs` enforces `memory` plus the 12 required `web_*` exports via
`REQUIRED_EXPORTS` and treats `web_error_ptr` and `web_error_len` as optional
diagnostics (`lastError()` returns `""` when either export is absent), although
`host/src/host.zig` and `platform.roc` always export all 14 `web_*` symbols.

### Calling Convention & Internal Runtime Symbols

- **JS / Wasm32 numeric mapping**: Zig `usize` and `u32` parameters and return
  values cross Wasm32 as `i32` (JS `number`; hosts coerce returned linear-memory
  pointers to unsigned offsets with `>>> 0`). Zig `u64` parameters (`seed` in
  `web_init`; `width` and `height` in `web_layout`) cross Wasm32 as `i64` (JS
  `BigInt`, normalized via `BigInt.asUintN(64, ...)` for `seed` and
  `toNonNegU64(...)` for viewport dimensions, which clamps non-finite or `<= 0`
  values to `0n` and truncates positive fractional numbers with
  `BigInt(Math.trunc(n))`).
- **Platform callback bridge (`platform.roc`)**: `platform.roc` requires the 8
  pure `program` callbacks (`init`, `update`, `view`, `layout`, `records`,
  `wants`, `snapshot`, `restore`) and provides the corresponding `roc_init`,
  `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`,
  `roc_snapshot`, and `roc_restore` entrypoints that box/unbox `Model` handles
  with `Box.box`/`Box.unbox` for `host/src/host.zig`.
- **Internal Roc runtime symbols**: `host/src/host.zig` defines six internal
  Roc runtime hooks (`roc_alloc`, `roc_dealloc`, `roc_realloc`, `roc_dbg`,
  `roc_expect_failed`, `roc_crashed`) exported with `.visibility = .hidden` for
  internal linking against the Roc object. They are **not** exported from the
  linked `.wasm` module (only linear `memory` and the 14 `web_*` symbols listed
  in `platform.roc`'s `targets.wasm32.exports` are Wasm module exports).
  `roc_dbg` and `roc_expect_failed` are no-ops in this freestanding target, and
  `roc_crashed` writes up to 4096 bytes into `last_crash` before calling
  `@trap()`.

## Buffer Ownership & Lifetime

1. For inputs (`web_update`, `web_restore`), the JS host (`_withInputBytes` in
   `web/runtime.mjs`) allocates `allocLen = Math.max(bytes.length, 1)` via
   `web_alloc(allocLen)`, copies `bytes` into `memory.buffer`, invokes the
   export with `(ptr, bytes.length)`, and releases the buffer in a `finally`
   block with `web_free(ptr, allocLen)`. When the export traps, `_withInputBytes`
   reads `lastError()` before freeing and guards `web_free(ptr, allocLen)` in a
   nested `try`/`catch` so a secondary free trap cannot mask the original guest
   crash diagnostic. `web_alloc` uses `std.heap.wasm_allocator` and traps on
   allocation failure rather than returning `0`.
2. For outputs (`web_view`, `web_layout`, `web_records`, `web_wants`,
   `web_snapshot`), the guest owns a single shared `RocStr` output slot whose
   previous contents are released on the next projection call. The host must
   copy or decode `[ptr .. ptr + web_out_len()]` before invoking another
   projection.
3. Read-only projections retain `model` internally (`increfBox`), so the same
   `model` handle remains valid until consumed by `web_update`. `web_restore`
   allocates and returns a fresh boxed `Model` without consuming any prior
   `model` handle.
4. On a guest crash (`roc_crashed`), `host/src/host.zig` copies
   `@min(len, 4096)` raw UTF-8 bytes into a static `[4096]u8` buffer (no
   trailing NUL byte) and traps (`@trap()`). After catching a Wasm trap, the
   host may read `[web_error_ptr() >>> 0 .. + web_error_len()]` from linear
   memory to surface the diagnostic message (`web/runtime.mjs` wraps non-empty
   messages as `Error("roc-web-wasm guest crashed: <msg>", { cause: err })`).

## Non-JS Hosts

The native desktop host in `../roc-egui/src/guest.rs` (used by
`../roc-semantic-desk`) also runs import-free `roc-web-wasm` v1 modules on
`wasmi` using a 9-export subset (`memory`, `web_abi_version`, `web_init`,
`web_alloc`, `web_free`, `web_update`, `web_records`, `web_view`,
`web_out_len`) with a 64 MiB linear memory limit, 500M fuel per call, a 256 KiB
input cap, and a 1 MiB output cap.
