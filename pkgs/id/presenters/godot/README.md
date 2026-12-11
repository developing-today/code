# ID Godot shell

This is a small Godot presenter for the unchanged Sketch app. Sketch continues
to run on an ordinary ID world host; this project joins that host through the
public shell WebSocket and displays its text view. It does not embed or copy
the app bundle.

## Join a world

Open the project in Godot 4.7.2 or later, run the main scene, and enter the
world WebSocket URL and a join capability issued for that world. For example:

```text
wss://world.example/ws/world
```

Use `wss://` when the presenter is served by HTTPS. The browser blocks insecure
WebSocket connections from a secure page. Desktop can use `ws://` on a trusted
local network. The capability is held only in the scene's input field and is
not saved by this project.

The presenter sends the contract's JSON `join` frame with the capability and
then an initial `resize` frame, requests full text views, and polls the Godot `WebSocketPeer` once per frame,
reads at most 32 pending packets in one frame, and displays each `view.data`
frame. This baseline ignores binary view patches and does not send app input;
those are later parity work.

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

The lane had neither `godot` nor `godot4` on `PATH`. Fleet run
[#48684367382](https://github.com/dezren39/fleet/actions/runs/48684367382)
downloaded and ran the official 4.7.2 binary: headless editor import completed
the first filesystem scan without a script parse error. GitHub Actions was
cancelled during post-command cleanup after the command output was captured.
The runner lacks fontconfig, so Godot reported that system font support was
disabled. Matching 4.7.2 export templates were not installed: Linux export needs
`linux_debug.x86_64` and `linux_release.x86_64`; Web export needs
`web_nothreads_debug.zip` and `web_nothreads_release.zip`. Both exports were
attempted and reported those files missing. The matching
`Godot_v4.7.2-stable_export_templates.tpz` archive is 1,281,349,702 bytes and
was not downloaded. A live Sketch view remains unverified because the lane has
no ordinary ID world host or join capability. The dated receipt records these
results and the next connection-smoke step.

## Protocol references

- [ID shell contract v1](../../contract/shell-contract.v1.json)
- [Godot WebSocketPeer 4.7 docs](https://docs.godotengine.org/en/4.7/classes/class_websocketpeer.html)
- [Godot Web export 4.7 docs](https://docs.godotengine.org/en/4.7/tutorials/export/exporting_for_web.html)
