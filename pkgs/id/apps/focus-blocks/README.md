# Focus Blocks

Open [Focus Blocks](https://id-launchpad.developing-today.workers.dev/try/#focus-blocks) or use a line-based host.

Enter `focus 09:00 25 5 4` to start at 9 AM and work four 25-minute blocks. With a five-minute break between blocks, you finish at 10:55. The last block ends the schedule. The app lists each start and stop, the total work minutes and the total rest minutes.

Use a 24-hour HH:MM start, 1 to 180 whole work minutes, 0 to 120 whole rest minutes and 1 to 12 blocks. Set rest to zero for back-to-back sessions. For an overnight plan, `focus 23:50 10 5 2` ends at 00:15 the following day. Day offsets count from the starting date. The app does no clock adjustment for daylight saving changes and sets no alarms.

## The game

A schedule is also a run: **finish every block before your energy hits 0.** You start each level at 100 energy. For each block, choose a pace:

- `steady` — finish the block for `work x 10` points (later blocks pay a rising bonus). Drain is `4 + work/5`, plus 3 per block already done, plus 1 per level above the first.
- `sprint` — finish it harder for `work x 15 + 50` points, at 6 + `work/10` extra drain.
- `recover` — buy back `12 + break` energy before a block, at a points penalty that rises with each use (40, then 80, then 120). At most three recovers per level, and never at full energy.

Between blocks the scheduled break restores energy equal to its minutes, so a sustainable plan (like the example) coasts while a brutal one (try `focus 09:00 180 0 12`) burns out. Every third block is a distraction surge: +6 drain, warned about in advance, along with low-energy and certain-burnout warnings. The view always shows level, blocks done, an energy bar, score, and the next block's steady/sprint drains.

Hitting 0 energy before the last block is a **burnout — you lose**; `restart` retries the plan and `undo` takes back the last block. Finishing the last block on empty still **wins**, with a bonus of 5 points per energy left plus 100 per level, and a grade from C to S against par (`blocks x work x 10`). Winning unlocks `next`: the next level adds a block (up to 12, then longer blocks, then shorter breaks) and carries your score over, banked so `restart` only replays the current level. `hint` reads the position and suggests a move; it costs nothing and is not recorded. Locked or pointless moves (`next` before a win, `recover` at full energy, playing after a burnout) are rejected with feedback and leave the save untouched.

The view ends with a fixed button row for host controls, text boxes and terminals:

```text
[steady] [sprint] [recover] [hint] [next] [restart] [undo] [example] [reset]
```

Arrow and word aliases are canonicalised to those commands before anything is recorded: `right`/`d`/`work`/`done` = `steady`, `up`/`w`/`push`/`rush` = `sprint`, `down`/`s`/`rest`/`break` = `recover`, `left`/`a` = `undo`, `tip` = `hint`, `retry`/`again`/`replay` = `restart`, `level` = `next`. Every accepted move is recorded in the workspace like a schedule, so `undo`/`redo`, history and presets step through moves too.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it. A snapshot of a fresh schedule is the legacy command (`focus 09:00 25 5 4`); mid-game it appends the run state, e.g. `focus 09:00 25 5 4 game 2 89 525 0 1 0` (blocks done, energy, score, banked score, level, recovers used), and restoring either form resumes exactly there. Rejected inputs retain the last good save.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Platforms and build

Declared in `app.toml` (`id = "focus-blocks"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/focus-blocks"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/focus-blocks-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Build & test:** From `pkgs/id/apps/focus-blocks/` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc  # 18 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/focus-blocks.wasm
bash web/build.sh       # outputs web/focus-blocks-web.wasm
bash stdio/build.sh     # outputs stdio/focus-blocks-stdio
```
