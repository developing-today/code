# Godot presenter baseline for #21847

Date: 2026-12-11  
Issue: [#21847](https://github.com/developing-today/code/issues/21847)  
Slice: first reusable Godot shell scaffold and export paths

## Scope

The project in `pkgs/id/presenters/godot/` joins an ordinary ID host at
`/ws/world` with v1 JSON `join` and initial `resize` frames and renders the
server's text `view.data`. The host keeps running the unchanged Sketch app from
`pkgs/id/apps/sketch/app.toml`. The presenter asks for full JSON views and
limits receive work to 32 packets per frame. It does not yet send input or
decode binary patches.

## Engine and export evidence

- Target engine: Godot 4.7.2 stable from the [official Godot download
  page](https://godotengine.org/download/). Fleet run
  [#48684367382](https://github.com/dezren39/fleet/actions/runs/48684367382)
  printed `4.7.2.stable.official.ed1daf0bf` and completed
  `--headless --editor --path pkgs/id/presenters/godot --quit`; the first file
  scan reached `[ DONE ]` with no script parse errors. The workflow was
  cancelled during post-command cleanup after the command output was captured.
- Runner runtime: Godot logged `Unable to load fontconfig, system font support
  is disabled.` The project import completed, but desktop system-font
  rendering was not verified.
- Export templates: matching 4.7.2 templates were absent. Linux export reported
  missing `linux_debug.x86_64` and `linux_release.x86_64`; Web export reported
  missing `web_nothreads_debug.zip` and `web_nothreads_release.zip`. Both
  commands were attempted and both exports are **unverified**. The matching
  `Godot_v4.7.2-stable_export_templates.tpz` archive is 1,281,349,702 bytes;
  it was not downloaded.
- Local prerequisite check: `command -v godot || command -v godot4` returned
  no executable.
- The lane shell also had no configured ordinary ID world host or join
  capability, so the live connection smoke is **unverified**.
- Godot's [WebSocketPeer documentation](https://docs.godotengine.org/en/4.7/classes/class_websocketpeer.html)
  describes a client that calls `connect_to_url`, polls regularly, and reads
  packets. Godot's [Web export documentation](https://docs.godotengine.org/en/4.7/tutorials/export/exporting_for_web.html)
  lists WebSocket client support and says single-threaded Web exports do not
  require cross-origin isolation headers. The project uses the built-in client
  and disables Web threads.

## Repeat commands

From `pkgs/id/presenters/godot/` with Godot 4.7.2 and matching export templates
installed:

```sh
godot --headless --editor --path . --quit
godot --path .
mkdir -p build/web
godot --headless --path . --export-debug Linux build/id-godot-shell.x86_64
godot --headless --path . --export-debug Web build/web/index.html
```

The remote run used the official 4.7.2 binary and the same project path. Its
import command exited successfully; export commands were blocked by the
missing template files listed above. For connection smoke, run either export,
enter an ordinary host URL ending in
`/ws/world` plus a world join capability, and confirm the status reaches
`Connected to <world>` followed by the Sketch `view.data`. The Web path must be
served over HTTP(S); use `wss://` for an HTTPS page.

The live connection remains **unverified**: the lane had no ordinary ID host
and no world join capability.

## Next slice

After the engine and templates are available, run both export commands against
one ordinary ID host and save the exact engine/template versions and join
receipt. Then add the scripted create, owner-scoped undo, rejected operation,
and reconnect parity trace from #21847.
