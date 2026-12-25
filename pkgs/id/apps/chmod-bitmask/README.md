# chmod and umask Helper

Enter `mode 750` or `mode 4755` to read an octal mode (3-digit or 4-digit with `setuid`/`setgid`/`sticky`) in every form at once: symbolic `rwxr-x---` (plus `s`/`S`/`t`/`T`), owner/group/other classes, and special bits. Enter `symbolic rwxr-x---` or `symbolic rwsr-xr-x` to go the other way.

- `umask 022 666` applies a mask (`requested AND NOT mask`), turning `666` into `644` and `777` into `755`.
- `delta 644 +x`, `delta 775 g-w`, `delta 644 o=r`, or `delta 755 u+s,g-x,o=r` applies symbolic permission clauses to a 3-digit or 4-digit octal mode.
- `table 750` or `table 4755` prints a binary/octal/symbolic permission breakdown table.
- Workspace commands (`id-utility-kit`): `presets`, `preset save|load|del <name>`, `history [clear]`, `pin a|b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Invalid entries leave the previous mode intact. Saves use `Workspace.encode_lines` (`ws1`); `restore` also accepts plain single-line commands. `records` emits `id.workspace/v1` graph proposals (`Graph.workspace_proposal`) and `id.backup/v2` manifests (`Backup.manifest_json`).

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

### Declared Manifest (`app.toml`)

- **App & Program:** `id = "chmod-bitmask"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/chmod-bitmask"`, `wasm_bundle = "web/chmod-bitmask-web.wasm"`
- **Purity, Permissions & Tests:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` and 20 inline `expect` checks in `core/App.roc`)
