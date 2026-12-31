# Study Cards on a Rust desktop

This optional [egui](https://www.egui.rs/) presenter runs the same import-free
`study-web.wasm` as the [browser app](../../apps/study/README.md). The
Rust window talks to Roc in process through Wasmi. It needs no server, browser
or terminal subprocess. Roc owns decks, review intervals, imports and exports.
Rust owns the layout, focus, controls and unsubmitted text.

## Try it

Build the browser guest once with the ID pinned toolchain. For this repository
use Fleet against a pushed commit. From a checkout with the built guest and native
binary, launch on a graphical desktop with OpenGL support.

```sh
pkgs/id/examples/roc-egui/target/debug/id-study-egui pkgs/id/apps/study/web/study-web.wasm
```

A nondefault `CARGO_TARGET_DIR` changes the native executable path.
The Rust app accepts exactly one local module path. Use the Study Cards artifact
from your build. Its app ID is checked on startup.

1. Choose **Load practice deck** to open the supplied SI cards, or enter a
   question and answer and choose **Add card**.
2. Think of your answer, then choose **Reveal answer**. Choose **Remembered**
   or **Missed**, followed by **Next due**. **Advance day** advances the
   explicit practice clock. Use Tab and Shift+Tab to move between controls
   and Enter or Space to activate a focused button.
3. Open **Exchange a deck or private progress**. Export and copy the deck.
   This includes answers. Export and save private progress separately. To resume,
   paste the deck into an empty session, replace the deck and then restore its
   matching progress. Replacing a nonempty deck can remove cards and their reviews.
   The UI uses the Roc guest's import rules for unchanged cards.

The desktop session lives only in memory. Closing the window discards
unexported changes. There is no implicit sync or background transmission.
The browser's storage and the desktop process stay separate.

## A small Rust host boundary

Use the package as a path dependency with `default-features = false` to omit
eframe and the windowing stack. The library target is `id_roc_web_guest`.
`Guest::new(bytes)` initializes the existing v1 ABI with seed zero,
`update(input)` sends participant 1's command or form event, `records()` returns owned JSON and
`view()` returns the guest view as owned UTF-8. The module has no host imports. The adapter
limits guest memory to 64 MiB, each call group to 500 million interpreter fuel
units, input to 256 KiB and each output document (`records()` and `view()`) to
1 MiB. Stop using an instance after a trap.
This binds 9 exports from the [web ABI](../roc-web-wasm/ABI.md) (`memory`,
`web_abi_version`, `web_init`, `web_alloc`, `web_free`, `web_update`,
`web_records`, `web_view`, and `web_out_len`); it does not call `web_layout`,
`web_wants` (governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
`web_snapshot`, `web_restore`, `web_error_ptr`, or `web_error_len`,
matching [`apps/study/app.toml`](../../apps/study/app.toml) (`purity = "pure"`,
`permissions = []`, `default_surface = "semantic"`, `line_mode = true`,
`wasm_bundle = "web/study-web.wasm"`), and it does not implement a general
semantic renderer or the full network shell.

Keep app-specific code at the presentation boundary. For example the Study
Cards presenter understands `revealed` and `due_today`. It never assigns a
box number, infers a review date or reconstructs an answer from a public deck.
The existing terminal platform still compiles its own native guest from the
shared Roc source.

## Verify

With the ID Roc, Zig, Binaryen, wasm-tools, Node.js and Rust toolchains
available, use this command body on Fleet from the repository root.

```sh
set -euo pipefail
bash pkgs/id/apps/study/web/build.sh
cd pkgs/id/examples/roc-egui
sha256sum ../../apps/study/web/study-web.wasm
export STUDY_ORACLE="$(mktemp)"
trap 'rm -f "$STUDY_ORACLE"' EXIT
node browser-oracle.mjs > "$STUDY_ORACLE"
nix develop ../../ --command cargo check --locked --no-default-features --lib
nix develop ../../ --command cargo build --locked
nix develop ../../ --command cargo test --locked -- --ignored --nocapture
```

The explicit integration test needs the compiled guest and generated oracle.
The browser's JS runtime runs in Node and records nine transitions. A headless
egui context drives the same Wasm bytes with actual pointer events, tessellates
each frame and compares every returned record. A disabled grade must have no
effect. After a miss and a successful review a fresh guest must recover the
same deck and personal history. This exercises widget behavior independently
of monitor, window manager and GPU qualification.

## Compare alternatives

[ID's reference client](../../crates/id-native-shell/README.md) uses Bevy.
Keep it for multi-world scenes and simulation. This secondary path tests a
different tradeoff on an ordinary reading and input task. No toolkit has a
measured performance lead here.

| Option                                                              | Distinct experiment                                                                                                                       |
| ------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| egui / eframe                                                       | Drive immediate-mode controls from the existing Roc records and verify the rendered result without a web view.                            |
| [Iced](https://iced.rs/)                                            | Route messages into the same guest. Compare focus restoration, text input and cancellation on a window resize.                            |
| [Slint](https://slint.dev/)                                         | Bind the same projection to declarative widgets. Compare desktop and a constrained display, measuring memory and refresh cost separately. |
| [Tauri](https://v2.tauri.app/) or [Dioxus](https://dioxuslabs.com/) | Compare reusing a web surface or a Rust component tree when the app needs native file pickers and a packaged desktop window.              |

Use [#22770](https://github.com/developing-today/code/issues/22770) for
the Iced and Slint comparison. Replay the same actions and check equality
before comparing startup, interaction latency, idle CPU, memory or bundle size.
The Bevy directory and graphical session lifecycle remain under
[#15022](https://github.com/developing-today/code/issues/15022).

To exercise a native window separately on Linux, use an isolated Xvfb display
with Mesa, Xauth, xdotool and Python Pillow. The smoke command sends pointer
events only within that temporary display. It checks the rendered start button
changes to the review controls. It requires the default light theme at 1× scale.

```sh
LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s "-screen 0 960x920x24" \
  python3 smoke-window.py target/debug/id-study-egui
```

## Host ABI & Platform Contract

- Runs import-free `wasm32` guests via [`src/guest.rs`](src/guest.rs) (`id_roc_web_guest`),
  binding 9 exports from [Web Wasm ABI v1](../roc-web-wasm/ABI.md) (`memory`,
  `web_abi_version() -> 1`, `web_init`, `web_alloc`, `web_free`, `web_update`,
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
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and the native `x64musl`
  3-callback stdio platform in [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` (including this egui comparison slice and the `study-web.wasm` guest it executes) is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), governed for producer patch exchanges by [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md), and runs via:

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts)
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts)
