# Grade & GPA Calculator

All arithmetic is exact fixed-point integer arithmetic (zero floats), rounded once at display. Invalid entries leave the previous result intact.

- `needed 82 40 90` — solves the final-exam score required for a target grade (reports `102.0%` as out of reach; `needed 82 40 86` solves to `92.0%`).
- `gpa A 3 B 4` — computes GPA from letter grades and credits (`A+`, `A`, `A-`, `B+`, `B`, `B-`, `C+`, `C`, `C-`, `D+`, `D`, `D-`, `F`; whole credits `1`–`30`).
- `cumul <prior_gpa> <prior_credits> <grade> <credits>...` — combines a prior cumulative GPA with a new term's grades (e.g. `cumul 3.50 60 A 3 B+ 3`).
- `target <prior_gpa> <prior_credits> <term_credits> <target_gpa>` — solves the term GPA required to reach a target cumulative GPA with reachability status (`Already secured`, `Achievable`, or `Out of reach (above 4.00)`).
- Workspace commands (`id-utility-kit`): `presets`, `preset save|load|del <name>`, `history [clear]`, `pin a|b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Saves use `Workspace.encode_lines` (`ws1`); `restore` also accepts plain single-line commands. `records` emits `id.workspace/v1` graph proposals (`Graph.workspace_proposal`) and `id.backup/v2` manifests (`Backup.manifest_json`).

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. `stdio` supports `records`, `snapshot`, `restore <text>`, `view`, and `quit`/`exit` with zero ANSI ESC bytes.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/grade-gpa-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/grade-gpa-calc-web.wasm"`.
