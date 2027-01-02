# ID Semantic Desk

Open one or more **trusted local** Roc web guests in one eframe desktop
window. The presenter reads only `web_view` and sends events through
`web_update`. It never needs a module-specific UI, a browser or a server.
The test suite uses records independently as a differential oracle.

## Launch

From a checkout with the compiled modules and executable, run the following
from the repository root. Adjust the binary path for a custom Cargo target.

```sh
pkgs/id/examples/roc-semantic-desk/target/debug/id-semantic-desk \
  pkgs/id/apps/study/web/study-web.wasm \
  pkgs/id/apps/checklist/web/checklist-web.wasm
```

- Enter a prompt and answer. Choose **Add Card**, **Reveal Answer** and
  **Remembered**. Tab and Shift+Tab move focus, Enter activates a button.
- Use **F6** or **Next app**. Press **F2** and type `add box1 Apples`,
  then press Enter. The new item appears in the table. Choose
  **Sync all replicas** and use F6 to return to the first app.
- Each guest keeps its own in-memory model. Switching discards drafts,
  command text, widget state and undelivered actions. It does not clear
  the operating system clipboard. Closing the process loses all models.

## Boundary

The input bar sends a literal command to the active guest only. The guest
interprets it. Forms submit the declared action and field names as JSON.
This host supports the basic document, page, section, card, toolbar, button,
heading, alert, list, panel, status, text, table and flat text-form elements
of semantic versions 1 and 2. The guest supplies the visible text, including
any explicit export it chooses to display. Unsupported elements show a
fallback. An unknown form control disables submission for that form.
A non-semantic response stops the affected session. No browser URL,
network, filesystem or clipboard services are provided to the module.

The [shared interpreter](../roc-egui/README.md) (`../roc-egui/src/guest.rs`)
binds 9 exports from [roc-web-wasm ABI v1](../roc-web-wasm/ABI.md) (`memory`,
`web_abi_version`, `web_init`, `web_alloc`, `web_free`, `web_update`,
`web_records`, `web_view`, and `web_out_len`), using seed zero, participant
one, 64 MiB memory, 500 million fuel per call group, 256 KiB input, and 1 MiB
output caps (leaving `web_layout`, `web_wants` — governed by
[`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
[`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol) —
`web_snapshot`, `web_restore`, `web_error_ptr`, and `web_error_len` unused).
The two bundled guests declare `default_surface = "semantic"`, `line_mode = true`,
and `purity = "pure"` in [`apps/study/app.toml`](../../apps/study/app.toml)
(`permissions = []`, `wasm_bundle = "web/study-web.wasm"`) and
[`apps/checklist/app.toml`](../../apps/checklist/app.toml)
(`permissions = ["graph", "graph.read"]`, `wasm_bundle = "web/checklist-web.wasm"`);
this experiment does not implement the entire ID shell or capability
negotiation. It is a separate Cargo project and leaves ID's CLI unchanged.

## Fleet verification

Use a pushed commit with the ID Roc and Zig versions, Binaryen, wasm-tools,
Node and Rust available. Execute this body from the repository root.

```sh
set -euo pipefail
bash pkgs/id/apps/study/web/build.sh
bash pkgs/id/apps/checklist/web/build.sh
cd pkgs/id/examples/roc-semantic-desk
export SEMANTIC_ORACLE="$(mktemp)"
trap 'rm -f "$SEMANTIC_ORACLE"' EXIT
node browser-oracle.mjs > "$SEMANTIC_ORACLE"
nix develop ../../ --command cargo build --locked
nix develop ../../ --command cargo test --locked -- --include-ignored --nocapture
sha256sum ../../apps/{study/web/study,checklist/web/checklist}-web.wasm target/debug/id-semantic-desk
LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s "-screen 0 960x960x24" \
  python3 smoke-window.py target/debug/id-semantic-desk
```

The last command needs Mesa, isolated Xvfb, Xauth, xdotool and Pillow.
It checks real native keyboard input, window identity and changed body pixels.
The Rust test uses egui pointer and text events, compares five complete
views and record documents against the same modules in the browser runtime
on Node, and tests drafts, stale callbacks and queued clipboard isolation.
Neither test certifies physical displays, assistive technology, IME or
other desktop operating systems. See [#22795](https://github.com/developing-today/code/issues/22795).

## Host ABI & Platform Contract

- **Bound Wasm guest ABI:** [`src/main.rs`](src/main.rs) drives trusted local guest modules via `id_roc_web_guest::Guest` against the 14-export [`roc-web-wasm` ABI v1](../roc-web-wasm/ABI.md) ([`../roc-web-wasm/platform.roc`](../roc-web-wasm/platform.roc), linear `memory` plus 14 `web_*` exports with `web_abi_version() -> 1`).
- **Capability boundary:** Guest capability negotiation (`wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol); `roc-semantic-desk` exposes no ambient host I/O to Wasm guests beyond its local semantic desktop bridge.
- **Peer platform contracts:** Distinct from the 16-export [Plaza ABI v1](../roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`) and the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../roc-stdio/platform.roc`](../roc-stdio/platform.roc)).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `roc-semantic-desk` desktop host example (`pkgs/id/examples/roc-semantic-desk`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) + manual `workflow_dispatch` (per-job timeouts `5`–`180` min)
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) + manual `workflow_dispatch` (per-job timeouts `5`–`60` min)
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) (`r3` flat Drive patch-series publication and verification contract)
