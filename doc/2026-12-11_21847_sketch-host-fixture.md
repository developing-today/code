# Sketch host fixture run: 2026-12-11

Slice 3 of [#21847](https://github.com/developing-today/code/issues/21847) verifies an isolated ID host serving the unchanged Sketch app. The host and all data lived in a per-run temporary directory; no persistent `id-primary` service or world was touched.

## Fleet run

- Result: [Fleet run 48742048385](https://github.com/dezren39/fleet/actions/runs/48742048385), successful.
- Target ref: `queue/28043-sketch-host-fixture`, target HEAD `98695e1a70ba1d3fcc793f57bcb7f9bcb06a116f`.
- Command: `bash scripts/godot-sketch-host-smoke.sh`.
- Receipt artifact: [`receipt.json`](https://github.com/dezren39/fleet/actions/runs/48742048385/artifacts/16501157230), under `fleet-output/godot-sketch-host-smoke/`.

The smoke used the repository pinned Roc compiler `nightly-2026-10-04-130536d`, Zig `0.16.0`, and the pinned Rust toolchain `1.99.1`. It built the actual Sketch program from `pkgs/id/apps/sketch/app.toml`, fetched the active module hash from the temporary host's read-only current-release endpoint using the short-lived spectator capability, and sent that hash with the shell v1 join. The `id-web` runtime was built from the ID flake with its package test phase disabled for this host smoke; unrelated package tests remain outside this slice's result.

## Host and shell result

- World: `lobby`; host node ID: `6fcd5019760a7afba6dd3eeda76eb69ec42d317fb6b67d192ead03f419fbfa88`.
- Temporary loopback ports: WebSocket `59547`, Iroh `60695`.
- Active module hash: `facaafe606c32676f3ffed8c4c9fa43ac2a9f0710c273ad01e1d3c72fa7bfc10`.
- Join snapshot: world `lobby`, sequence `1`.
- View oracle: semantic title `Sketch Canvas`; `visible=0`, `tombstones=0`, `outcome=init`; committed list empty, tombstones `(none)`, and SVG preview is `<svg viewBox="0 0 400 300"></svg>`.
- Cleanup: host process stopped and temporary host/guest data deleted before receipt creation.
- Credentials: the receipt contains only the fixed descriptions `ephemeral; not recorded` and `spectator; expires in 1h; 10 uses; not recorded`; neither secret value appears in logs or artifacts.

The downloaded receipt contains the full `view_data` returned by the temporary host, along with the active module hash, snapshot cursor, ports, toolchain versions, and cleanup result.
