# Race Pace & Split Calculator

Enter `pace` followed by a finish time and a distance in kilometres to see the target pace and every cumulative kilometre split. For example, `pace 50:00 10` reports a 5:00/km target pace and lists all 10 kilometre splits (5:00, 10:00, …, 50:00), summing exactly to 50:00. Enter `predict` followed by a finish time and two distances for an even-pace prediction between race distances: `predict 50:00 10 20` predicts 1:40:00 for 20 km at the same 5:00/km pace.

Finish times are `minutes:seconds` (`50:00`) or `hours:minutes:seconds` (`1:30:00`); distances are whole kilometres from 1 to 200. When a finish time does not divide evenly across the distance, the first splits are one second longer, so the splits still sum exactly to the finish time. Single-line commands are bounded to 4000 UTF-8 bytes (`core/App.roc`), and invalid entries are a typed error in the panel that leave the previous result intact.

## Platforms and capabilities

Declared in `app.toml`:

- Route: `/race-pace-splits` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "semantic"`, `line_mode = true`
- Web WASM bundle: `web/race-pace-splits-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Hosts and checks

Use `example` to try it, `help` for usage, and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which restates the current calculation as a `pace <time> <km>` command in plain form (non-`pace ` snapshots fall back to `init(0)`).

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory (`pkgs/id/apps/race-pace-splits/`).

```sh
roc test core/main.roc        # 17 expect checks in core/App.roc
bash program/build.sh         # builds program/race-pace-splits.wasm
bash web/build.sh             # builds web/race-pace-splits-web.wasm
bash stdio/build.sh           # builds stdio/race-pace-splits-stdio
```
