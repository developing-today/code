# Solar Tilt Planner

Enter `plan` followed by the latitude in degrees and the offset in degrees east of your time-zone meridian. For example, `plan 40 5` at latitude 40° gives a winter tilt of 55° (latitude + 15), a summer tilt of 25° (latitude − 15, never below zero) and a year-round tilt of 40°. Five degrees east of the meridian moves solar noon 4 × 5 = 20 minutes earlier, to 11:40 clock time before any daylight-saving shift.

Latitude 1 to 70 degrees, offset 0 to 60 degrees east. Invalid entries leave the previous plan intact. Keep panels clear of shade between 09:00 and 15:00 solar time for the best yield.

Workspace commands (powered by `id-utility-kit`): `seasons`, `ascii` (escape-free `<= 78`-column view), `preset save <name>`, `preset load <name>`, `preset del <name>`, `preset defaults` (featured presets: `tropical`, `temperate`, `northern`), `presets`, `history`, `history clear`, `pin a [seq]`, `pin b [seq]`, `pins clear`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Arcade challenge

Type `play` (or tap **play**) to start an 8-job solar campaign: each job gives a latitude and asks for the winter or summer tilt in degrees, or an offset east of the time-zone meridian and asks for the solar-noon shift in minutes, and you must answer exactly. The rules are the calculator's: winter tilt is latitude + 15, summer tilt is latitude - 15 (never below zero), year-round tilt is the latitude, and solar noon shifts 4 minutes earlier per degree east. Jobs escalate from latitude 40 in winter (55 degrees) through summer tilts and noon shifts to 15 degrees east of the meridian (a 60-minute shift). The seed variant (`seed % 4`) and the round shift every job input by `((seed % 4) + round - 1) % 6`, so seed 0 round 1 is the original campaign and memorised answers stop working on other seeds and later rounds.

You get 3 tries per job and 3 lives per campaign in round 1: three misses on one job cost a life and retry it, and losing the last life ends the campaign. A correct answer scores `50 + 25 x job + 25 x unused tries + 10 x streak + 25 x (round - 1)`, minus any hint debt paid; a miss costs 10 points. Final grades run D (under 700) through C/B/A to S (1800+). Commit an answer with `answer <n>`, a bare number, or `+` / `-` to set your pick then `answer`. The view shows a verbatim, state-aware button row (for example `Buttons: [answer] [+] [-] [hint] [quit] [reset]` mid-job, `Buttons: [play] [reset]` idle, `Buttons: [next] [play] [quit] [reset]` after a win or loss; `[hint]` disappears at the cap and `[undo]` appears once a move can be taken back), and the button deck, typed commands and terminal all drive those same commands. `hint` gives up to 3 staged hints per job attempt; each adds 15 points of debt, paid out of the next award and kept through `undo`, `quit`, `reset` and retry, so hints are never free. `undo` restores position only - it never refunds tries, lives, score, hints or debt, and cannot revive a finished campaign. `score` shows the standings, `next` after a win or loss escalates to a harder round (round 2+ allows 2 tries per job, round 3+ only 2 lives, with shifted inputs and a round bonus) while `play` there restarts round 1, and `quit` leaves the game keeping the round and debt. Junk or malformed commands are answered with a usage/unknown notice and change nothing. The calculator and workspace are paused mid-job - quit first - using the calculator after a win or loss clears the campaign, and `example` bypasses the pause and clears it too. Campaign state rides in a `game ...` suffix on the snapshot, with seed/round/debt in an additive ` x2 <seed> <debt> <round>` suffix emitted only when non-default, so older snapshots without either restore exactly as before; snapshots describing unreachable campaign states (impossible score/streak/lives/tries, a win off job 8, bad debt) fall back cleanly.

## Hosts and checks

Use `example` to try it and `reset` to clear the campaign back to round 1 - reset keeps your plan, workspace, seed variant and unpaid hint debt. Each host uses the same pure Roc program and requests no permissions. A host can save the canonical snapshot string (`plan <lat> <offset>`); malformed snapshots fall back cleanly to the initial state.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc        # 28 expect checks in core/App.roc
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

## Host ABI & Platform Contracts

- **Canonical ABI specs:** [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), [`roc-stdio` README](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
- **Manifest (`app.toml`):** `id = "solar-tilt-planner"`, `name = "Solar Tilt Planner"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/solar-tilt-planner"`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/solar-tilt-planner-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Target bindings:** `program/main.roc:10` (`App.program` on [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)), `web/main.roc:10` (`App.program` on [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)), and `stdio/main.roc:10` (`App.stdio_program` on [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), Zig host [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig))
- **Core ABI hooks & host wants:** `purity = "pure"`, `permissions = []`; `core/App.roc` exports `wants = |_model| "{}"` (`core/App.roc:84-85`) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), alongside `layout` (`core/App.roc:93-94`), `records` (`core/App.roc:130-131`), `snapshot` (`core/App.roc:1162-1163`), and `restore` (`core/App.roc:1207-1208`)

## Manifest Drift Audit

Audited at base `bbea001f59a626d1c80e8aeb1e63fdb17d5720d5` (run `20270101-185857z`, model `Gemini`, `2027-01-01T18:58:57Z` / `2027-01-01T12:58:57-06:00`, seed `Gemini|2027-01-01T18:58:57Z|2027-01-01T12:58:57-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "solar-tilt-planner"`, `name = "Solar Tilt Planner"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/solar-tilt-planner"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/solar-tilt-planner-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 85-85); **28** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
