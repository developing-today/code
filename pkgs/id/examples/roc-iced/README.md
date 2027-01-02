# Study Cards with Iced

This message-driven Rust window uses the same Wasm artifact as the browser
and the [egui presenter](../roc-egui/README.md). It depends on only the
[guest library](../roc-egui/src/guest.rs) in that package, which binds 9
exports from [roc-web-wasm ABI v1](../roc-web-wasm/ABI.md) (`memory`,
`web_abi_version`, `web_init`, `web_alloc`, `web_free`, `web_update`,
`web_records`, `web_view`, and `web_out_len`) with 64 MiB memory, 500 million
fuel per call group, 256 KiB input, and 1 MiB output caps (leaving
`web_layout`, `web_wants` (governed by
[`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
[`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
`web_snapshot`, `web_restore`, `web_error_ptr`, and `web_error_len`
unused, matching [`apps/study/app.toml`](../../apps/study/app.toml)
(`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`,
`line_mode = true`, `wasm_bundle = "web/study-web.wasm"`)). The Iced
build selects Tiny Skia, leaving the
egui, eframe and wgpu renderers disabled.
No browser, server or terminal process is used by the window.

## Review a deck

From the repository root, use the binary and Wasm artifact built below.

```sh
pkgs/id/examples/roc-iced/target/debug/id-study-iced \
  pkgs/id/apps/study/web/study-web.wasm \
  pkgs/id/apps/study/examples/si-prefixes.json
```

Adjust the executable path if using a separate Cargo target directory.
Use your own nonempty Study Cards deck instead of the example to study
different material. Add a third path to restore your matching private
progress on startup. Use only a known build of the Study Cards guest.

| Key    | Action                                        |
| ------ | --------------------------------------------- |
| N      | Select the first due card                     |
| R      | Reveal or hide its answer                     |
| M or K | Mark a revealed due card missed or remembered |
| D      | Advance the practice clock one day            |
| C      | Copy the deck including answers               |
| S      | Copy private progress                         |

Use the buttons or plain letter keys. Before closing, press **S**, paste
into a separate private UTF-8 file and save it. The app writes nothing to
disk. Clipboard history or clipboard sync can retain copies. Keep the
original deck separate. Only use **C** when you also need to copy the
public deck. This host focuses on reviewing existing decks. Use egui or
the browser for authoring.

## Verify with Fleet

From a pushed ID checkout with pinned Roc and Zig, Binaryen, wasm-tools,
Node and Rust available, run this command body on Fleet.

```sh
set -euo pipefail
bash pkgs/id/apps/study/verify.sh
cd pkgs/id/examples/roc-iced
nix develop ../../ --command cargo build --locked
nix develop ../../ --command cargo test --locked -- --ignored --nocapture
xvfb-run -a -s "-screen 0 960x920x24" python3 smoke-window.py target/debug/id-study-iced
```

The final Linux smoke check requires Xvfb, Xauth, xdotool, xclip and a
working X11 desktop runtime. **Use an isolated display.** It sends real
keyboard input, changes the clipboard and resizes the window. It verifies
the two exchanged documents using only the synthetic practice deck.

The Rust test compares both documents to the compiled stdio application
after a miss and again after restarting, restoring and grading the next
day. Duplicate button callbacks carry the old view revision and are ignored.
Repeated view construction never mutates the guest. The test also checks
hidden answers, bad imports and the shared library's semantic view output.

This is the Iced experiment in [#22770](https://github.com/developing-today/code/issues/22770);
the software-rendered Slint comparison slice lives alongside it in
[`../roc-slint/README.md`](../roc-slint/README.md). Committed IME text,
assistive technology and timed measurements on physical devices remain
separate work. Software display evidence covers the tested configuration only.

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

Scheduled validation for `pkgs/id` (including this Iced comparison slice and the `study-web.wasm` guest it executes) is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via:

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts)
