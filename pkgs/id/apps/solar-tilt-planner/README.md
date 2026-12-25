# Solar Tilt Planner

Enter `plan` followed by the latitude in degrees and the offset in degrees east of your time-zone meridian. For example, `plan 40 5` at latitude 40° gives a winter tilt of 55° (latitude + 15), a summer tilt of 25° (latitude − 15, never below zero) and a year-round tilt of 40°. Five degrees east of the meridian moves solar noon 4 × 5 = 20 minutes earlier, to 11:40 clock time before any daylight-saving shift.

Latitude 1 to 70 degrees, offset 0 to 60 degrees east. Invalid entries leave the previous plan intact. Keep panels clear of shade between 09:00 and 15:00 solar time for the best yield.

Workspace commands (powered by `id-utility-kit`): `seasons`, `ascii` (escape-free `<= 78`-column view), `preset save <name>`, `preset load <name>`, `preset del <name>`, `preset defaults` (featured presets: `tropical`, `temperate`, `northern`), `presets`, `history`, `history clear`, `pin a [seq]`, `pin b [seq]`, `pins clear`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Arcade challenge

Type `play` (or tap **Play**) to start an 8-job solar campaign: each job gives a latitude and asks for the winter or summer tilt in degrees, or an offset east of the time-zone meridian and asks for the solar-noon shift in minutes, and you must answer exactly. The rules are the calculator's: winter tilt is latitude + 15, summer tilt is latitude - 15 (never below zero), year-round tilt is the latitude, and solar noon shifts 4 minutes earlier per degree east. Jobs escalate from latitude 40 in winter (55 degrees) through summer tilts and noon shifts to 15 degrees east of the meridian (a 60-minute shift).

You get 3 tries per job and 3 lives per campaign: three misses on one job cost a life and retry it, and losing the last life ends the campaign. A correct answer scores `50 + 25 x job + 25 x unused tries + 10 x streak - 15 x hints`; a miss costs 10 points. Commit an answer with `answer <n>`, a bare number, or `+` / `-` to set your pick then `answer` (the button row `[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]` drives the same commands). `hint` gives up to 3 staged hints per job, `undo` takes back one move, `score` shows the standings, `next` restarts after a win or loss, and `quit` leaves the game. The calculator and workspace are paused mid-job - quit first - using the calculator after a win or loss clears the campaign, and `example` bypasses the pause and clears it too. Campaign state rides in a `game ...` suffix on the snapshot, so older snapshots without it restore exactly as before.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the canonical snapshot string (`plan <lat> <offset>`); malformed snapshots fall back cleanly to the initial state.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc        # 24 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

### Declared Manifest (`app.toml`)

- **Identity & Program:** `id = "solar-tilt-planner"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/solar-tilt-planner"` (`mode = "adapter"`), `wasm_bundle = "web/solar-tilt-planner-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`)
