# Study Cards with Iced

This message-driven Rust window uses the same Wasm artifact as the browser
and the [egui presenter](../roc-egui/README.md). It depends on only the
[guest library](../roc-egui/src/guest.rs) in that package. The Iced build
selects Tiny Skia, leaving the egui, eframe and wgpu renderers disabled.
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

| Key | Action |
| --- | --- |
| N | Select the first due card |
| R | Reveal or hide its answer |
| M or K | Mark a revealed due card missed or remembered |
| D | Advance the practice clock one day |
| C | Copy the deck including answers |
| S | Copy private progress |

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
cargo build --locked
cargo test --locked -- --ignored --nocapture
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

This is the Iced experiment in [#22770](https://github.com/developing-today/code/issues/22770).
Slint, committed IME text, assistive technology and timed measurements on
physical devices remain separate work. Software display evidence covers
the tested configuration only.
