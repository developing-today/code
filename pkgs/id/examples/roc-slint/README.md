# Study Cards with Slint's software renderer

This is an optional declarative Slint presenter for the same
`study-web.wasm` guest used by the browser and the egui/Iced examples. It
uses the shared `id_roc_web_guest` adapter from `roc-egui`
([`../roc-egui/src/guest.rs`](../roc-egui/src/guest.rs)), which binds 9
exports from [`roc-web-wasm` ABI v1](../roc-web-wasm/ABI.md) (`memory`,
`web_abi_version`, `web_init`, `web_alloc`, `web_free`, `web_update`,
`web_records`, `web_view`, and `web_out_len`) with 64 MiB memory, 500
million fuel per call group, 256 KiB input, and 1 MiB output caps (leaving
`web_layout`, `web_wants` (governed by
[`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
[`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
`web_snapshot`, `web_restore`, `web_error_ptr`, and `web_error_len`
unused, matching [`apps/study/app.toml`](../../apps/study/app.toml)
(`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`,
`line_mode = true`, `wasm_bundle = "web/study-web.wasm"`)), runs the
guest in-process through Wasmi, and
selects Slint 1.19.1's software renderer.
Slint, its window backend, and the clipboard crate are isolated to this
standalone example; the default ID workspace and CLI do not depend on them.
Its `shell.nix` extends the pinned ID development shell with fontconfig for
Slint's system-font discovery, without adding it to the ID runtime package.

No browser, server, or terminal process participates in the window's
runtime. The stdio host is used only as the test oracle. The window writes
nothing implicitly: copy the public deck and private progress separately
before closing. The deck contains answers; progress can reveal study
history. Clipboard managers may retain copied text.

## Run

Build the same Study Cards WebAssembly and stdio artifacts, then build and
launch the optional presenter from the repository root:

```sh
nix develop --impure --expr 'import ./pkgs/id/examples/roc-slint/shell.nix' --command bash
```

Inside that shell, from the repository root:

```sh
bash pkgs/id/apps/study/verify.sh
cargo build --locked --manifest-path pkgs/id/examples/roc-slint/Cargo.toml
SLINT_BACKEND=winit-software pkgs/id/examples/roc-slint/target/debug/id-study-slint \
  pkgs/id/apps/study/web/study-web.wasm \
  pkgs/id/apps/study/examples/si-prefixes.json
```

Pass a third path to restore matching private progress on startup. The
presenter accepts a known Study Cards guest and a nonempty deck; it does not
create a deck or infer schedule state itself.

| Key    | Action                                        |
| ------ | --------------------------------------------- |
| N      | Select the next due card                      |
| R      | Reveal or hide its answer                     |
| M or K | Mark a revealed due card missed or remembered |
| D      | Advance the explicit practice clock one day   |
| C      | Copy the public deck JSON                     |
| S      | Copy private progress JSON                    |

The corresponding buttons remain available in the window. Slint's keyboard
bindings are logical keys; native IME composition, focus restoration after
resize, assistive technology, target-device behavior, and measured resource
use are not qualified by this slice.

## Verify

With the pinned Roc/Zig/Binaryen/wasm-tools/Node toolchain available, use the
same synthetic SI-prefix deck for the browser, stdio, and Slint hosts:

```sh
nix develop --impure --expr 'import ./pkgs/id/examples/roc-slint/shell.nix' --command bash -c '
  set -euo pipefail
  bash pkgs/id/apps/study/verify.sh
  cargo test --locked --manifest-path pkgs/id/examples/roc-slint/Cargo.toml
  cargo test --locked --manifest-path pkgs/id/examples/roc-slint/Cargo.toml \
    --test study_parity -- --ignored --nocapture
'
```

The ignored host-parity test is explicit because it needs the compiled
`study-web.wasm` and `study-stdio` files produced by `verify.sh`. Its oracle
is the stdio host's exact public deck and private schedule documents after
select/reveal/miss, save, close, restore, and next-day review. It checks that
the answer is absent before reveal, redraws are observational, and a duplicate
callback with an old view revision cannot grade twice. Unit tests also pin the
revision guard independently.

## Scope

This is the software-rendered Slint comparison slice for
[#22770](https://github.com/developing-today/code/issues/22770). It does not
claim accessibility, IME, device support, performance, or promotion over
the existing egui/Iced presenters. No benchmark or ranking is included.

## Host ABI & Platform Contract

- Runs import-free `wasm32` guests via [`../roc-egui/src/guest.rs`](../roc-egui/src/guest.rs)
  (`id_roc_web_guest`), binding 9 exports from [Web Wasm ABI v1](../roc-web-wasm/ABI.md)
  (`memory`, `web_abi_version() -> 1`, `web_init`, `web_alloc`, `web_free`, `web_update`,
  `web_records`, `web_view`, and `web_out_len`) out of the 14 `web_*` exports + `memory`
  (12 required exports plus 2 optional diagnostic exports: `web_error_ptr`, `web_error_len`),
  with 64 MiB linear memory, 500M fuel per call group, 256 KiB input, and 1 MiB output caps.
- Leaves `web_layout`, `web_wants` (governed by
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
  `web_snapshot`, `web_restore`, `web_error_ptr`, and `web_error_len` unused,
  matching [`apps/study/app.toml`](../../apps/study/app.toml) (`purity = "pure"`,
  `permissions = []`).
- Distinct from the 8-callback [Plaza ABI v1](../roc-world/ABI.md) (16 `plaza_*`
  exports + `memory`, `plaza_abi_version() -> 1`, plus paired startup profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and the native `x64musl` and `arm64musl`
  3-callback stdio platform in [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` (including this Slint comparison slice and the `study-web.wasm` guest it executes) is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via:

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts)
