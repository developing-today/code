# ID Godot shell

This is a small Godot presenter for the unchanged Sketch app. Sketch continues
to run on an ordinary ID world host; this project joins that host through the
public shell WebSocket and displays its text view. It does not embed or copy
the app bundle.

## Join a world

Open the project in Godot 4.7.2 or later, run the main scene, and enter the
world WebSocket URL, world name (default `lobby`), and a join capability issued for that world. For example:

```text
wss://world.example/ws/world
```

Use `wss://` when the presenter is served by HTTPS. The browser blocks insecure
WebSocket connections from a secure page. Desktop can use `ws://` on a trusted
local network. The capability is held only in memory, cleared from the input
field on connection, and not saved by this project. Web hosting must allow the
Bearer-authenticated HTTP preflight as well as the WebSocket; a same-origin
reverse proxy for `/api/world/current-release` and `/ws/world` avoids CORS.

Before opening the socket, the presenter requests the selected world's
`/api/world/current-release` with the capability as a Bearer credential. It
requires a valid `active_module_hash` and binds the contract's JSON `join`
frame to it via `expected_module_hash`. This binds the current module, not a
signed publisher identity. The presenter sends the capability and world and
then an initial `resize` frame (clamped to `width` `1..500` from
`roundi(size.x / 8.0)` and `height` `1..200` from `roundi(size.y / 16.0)` in
`main.gd`), requests full text views, and polls the Godot `WebSocketPeer` once
per frame, reads at most 32 pending packets in one frame, and displays each
`view.data` frame. Binary WebSocket frames are explicitly rejected with an
error status (`Unexpected binary frame; this baseline requests JSON views`),
while other text contract frames (`event`, `reply`, etc.) are ignored and this
read-only baseline does not send app input; those are later parity work.

For non-interactive smoke runs, `main.gd` also reads `window.__ID_GODOT_SMOKE`
on web builds (deleting the property immediately when connecting) or
`ID_GODOT_SMOKE=1` with `ID_WORLD_WS_URL`, `ID_WORLD_CAPABILITY`, and optional
`ID_WORLD_NAME` (default `lobby`) on desktop builds.

## Reproducible paths

From this directory, with the Godot 4.7.2 editor/engine and its matching export
templates installed:

```sh
godot --headless --editor --path . --quit
godot --path .
mkdir -p build/web
godot --headless --path . --export-debug Linux build/id-godot-shell.x86_64
godot --headless --path . --export-debug Web build/web/index.html
```

Run the desktop export directly. Serve the Web export from an HTTP server; use
HTTPS when the world endpoint is `wss://`. Enter the same host URL and world
capability in either build. Godot 4.7.2's WebSocketPeer is the built-in WebSocket
client. The Web export uses the single-threaded preset and does not require
cross-origin isolation headers. The hosting page still needs a secure context
to use `wss://` without mixed-content restrictions.

The [slice-2 receipt](../../../../doc/2026-12-11_21847_godot-slice-2.md)
records successful exports with the official 4.7.2 matching templates.
The [slice-4 receipt](../../../../doc/2026-12-11_21847_godot-slice-4.md)
tracks the actual desktop and browser initial-view integration against the
merged disposable Sketch host. The repeatable remote command is:

```sh
bash scripts/godot-sketch-presenter-smoke.sh
```

Run that command from the repository root in the Fleet build image, not from
this project directory. It builds and launches both exports; HTTP 200 for the
Web export alone is not its oracle.

## Protocol references

- [ID shell contract v1](../../contract/shell-contract.v1.json)
- [Godot WebSocketPeer 4.7 docs](https://docs.godotengine.org/en/4.7/classes/class_websocketpeer.html)
- [Godot Web export 4.7 docs](https://docs.godotengine.org/en/4.7/tutorials/export/exporting_for_web.html)

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).

## Plaza, Web Wasm, and Stdio ABI Cross-References

The Godot presenter communicates solely over the public shell WebSocket contract; the hosted guest module itself executes on the world host under the pinned platform ABI contracts (audited at `45e7768a214b`):

- **Plaza Wasm ABI (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) specifies exported linear `memory` and the 16 `plaza_*` host/guest symbols implemented across [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig), [`examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc), and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI (`roc-web-wasm`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) specifies exported linear `memory` and the 14 `web_*` exports implemented across [`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig) and [`examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc).
- **Stdio platform (`roc-stdio`):** [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) exposes the 3 pure guest entrypoints (`roc_init`, `roc_update`, `roc_view`).
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
