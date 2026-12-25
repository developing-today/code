# chmod and umask Helper

Enter `mode 750` or `mode 4755` to read an octal mode (3-digit or 4-digit with `setuid`/`setgid`/`sticky`) in every form at once: symbolic `rwxr-x---` (plus `s`/`S`/`t`/`T`), owner/group/other classes, and special bits. Enter `symbolic rwxr-x---` or `symbolic rwsr-xr-x` to go the other way.

- `umask 022 666` applies a mask (`requested AND NOT mask`), turning `666` into `644` and `777` into `755`.
- `delta 644 +x`, `delta 775 g-w`, `delta 644 o=r`, or `delta 755 u+s,g-x,o=r` applies symbolic permission clauses to a 3-digit or 4-digit octal mode.
- `table 750` or `table 4755` prints a binary/octal/symbolic permission breakdown table.
- Workspace commands (`id-utility-kit`): `presets`, `preset save|load|del <name>`, `history [clear]`, `pin a|b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Challenge mode

Type `play` for an 8-round arcade challenge over this calculator's own domain: guess the exact whole-number answer (`guess <n>` or a bare number, or move the pick with `+`/`-` — `up`/`down` move it by 10 — and commit with `guess`). Rounds escalate from symbolic→octal (`rwxr-x---` → `750`, `rw-r-----` → `640`), through decimal values (mode `755` → `493`) and `umask` (`022` on `777` → `755`), to special bits (`rwsr-xr-x` → `4755`, mode `4755` → `2541` decimal), symbolic `delta` (`777 o-wx,g-w` → `754`), and a mixed final round (requested `777` under umask `077`, then `+x` → `711`). Leading zeros are fine, so `guess 0750` answers 750; an unparseable guess costs no try.

- Three tries a round, three lives a campaign. A wrong guess says too high or too low (with a `Close!` flag within a tenth of the answer); failing a round costs a life and retries the same round, and a `DANGER` warning shows on the last life or try.
- A correct answer scores 60 + 20×tries-left + 10×round + 25×streak points (a perfect campaign scores 2020); `hint` (alias `clue`) shaves 15 points off the round's award each time it is used.
- `score` shows the live HUD (`Score`/`Round`/`Lives`/`Tries`/`Streak`/`Pick`, under a `GOAL round n/8` prompt). Clearing round 8 wins (`YOU WIN!`); losing all 3 lives loses (`GAME OVER.`). `next` or `again` restarts after a win or loss, `quit` (alias `stop`) leaves mid-campaign, and `help` explains the commands.
- Legacy aliases still work: `challenge [seed]`/`start` start the (fixed) campaign, `answer <n>` guesses, `restart` starts over at once, and `skip` gives up a round for a life.
- The calculator and workspace pause while a round is live — guess, hint, or quit first. Buttons for Play/Guess/Hint/Next are declared via `Panel.with_actions` for the default-controls deck; text input and the Quake terminal drive the same commands. Challenge state rides in snapshots as a `; game …` suffix; legacy snapshots without it restore idle.

Invalid entries leave the previous mode intact. Saves use `Workspace.encode_lines` (`ws1`) plus the challenge suffix above; `restore` also accepts plain single-line commands and suffix-free legacy snapshots (restored idle). `records` emits `id.workspace/v1` graph proposals (`Graph.workspace_proposal`) and `id.backup/v2` manifests (`Backup.manifest_json`).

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
- **Purity, Permissions & Tests:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` and 26 inline `expect` checks in `core/App.roc`)
