# `roc-web-wasm` ABI v1

Every module built against `pkgs/id/examples/roc-web-wasm/platform.roc` is an
**import-free `wasm32` module** (no WASI, no JS host imports; instantiates with
`WebAssembly.instantiate(bytes, {})`) that exports linear `memory` and the
following `web_*` symbols:

| Export            | Signature                                                             | Description                                                                                                           |
| :---------------- | :-------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| `web_abi_version` | `() -> u32`                                                           | Returns `1`.                                                                                                          |
| `web_alloc`       | `(len: usize) -> usize`                                               | Allocate `len` bytes in guest linear memory for input transfer.                                                       |
| `web_free`        | `(ptr: usize, len: usize) -> ()`                                      | Free a buffer allocated with `web_alloc`.                                                                             |
| `web_init`        | `(seed: u64) -> usize`                                                | Call `program.init(seed)` and return an opaque boxed `Model` pointer.                                                 |
| `web_update`      | `(model: usize, participant: usize, ptr: usize, len: usize) -> usize` | Decode UTF-8 input slice `[ptr..ptr+len]`, call `program.update(model, participant, ev)`, return new `Model` pointer. |
| `web_view`        | `(model: usize) -> usize`                                             | Call `program.view(model)`; returns UTF-8 byte pointer, length in `web_out_len()`.                                    |
| `web_layout`      | `(model: usize, width: u64, height: u64) -> usize`                    | Call `program.layout(model, width, height)`; returns UTF-8 byte pointer, length in `web_out_len()`.                   |
| `web_records`     | `(model: usize) -> usize`                                             | Call `program.records(model)`; returns JSON UTF-8 byte pointer, length in `web_out_len()`.                            |
| `web_wants`       | `(model: usize) -> usize`                                             | Call `program.wants(model)`; returns capability-wants JSON pointer, length in `web_out_len()`.                        |
| `web_snapshot`    | `(model: usize) -> usize`                                             | Call `program.snapshot(model)`; returns snapshot UTF-8 pointer, length in `web_out_len()`.                            |
| `web_restore`     | `(ptr: usize, len: usize) -> usize`                                   | Call `program.restore(text)` and return a fresh boxed `Model` pointer.                                                |
| `web_out_len`     | `() -> usize`                                                         | Byte length of the most recent projection (`view`, `layout`, `records`, `wants`, `snapshot`).                         |
| `web_error_ptr`   | `() -> usize`                                                         | Pointer to the diagnostic buffer populated by `roc_crashed` before trapping.                                          |
| `web_error_len`   | `() -> usize`                                                         | Valid byte length in the crash diagnostic buffer (at most 4096 bytes).                                                |

## Buffer Ownership & Lifetime

1. For inputs (`web_update`, `web_restore`), the JS host allocates
   `allocLen = Math.max(bytes.length, 1)` via `web_alloc(allocLen)`, copies
   `bytes` into `memory.buffer`, invokes the export with `(ptr, bytes.length)`,
   and releases the buffer in a `finally` block with `web_free(ptr, allocLen)`.
2. For outputs (`web_view`, `web_layout`, `web_records`, `web_wants`,
   `web_snapshot`), the guest owns a single shared `RocStr` output slot whose
   previous contents are released on the next projection call. The host must
   copy or decode `[ptr .. ptr + web_out_len()]` before invoking another
   projection.
3. Read-only projections retain `model` internally (`increfBox`), so the same
   `model` handle remains valid until consumed by `web_update`.
