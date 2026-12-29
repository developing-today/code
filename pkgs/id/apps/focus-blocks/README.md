# Focus Blocks

Open [Focus Blocks](https://id-launchpad.developing-today.workers.dev/try/#focus-blocks) or use a line-based host.

Enter `focus 09:00 25 5 4` to start at 9 AM and work four 25-minute blocks. With a five-minute break between blocks, you finish at 10:55. The last block ends the schedule. The app lists each start and stop, the total work minutes and the total rest minutes.

Use a 24-hour HH:MM start, 1 to 180 whole work minutes, 0 to 120 whole rest minutes and 1 to 12 blocks. Set rest to zero for back-to-back sessions. For an overnight plan, `focus 23:50 10 5 2` ends at 00:15 the following day. Day offsets count from the starting date. The app does no clock adjustment for daylight saving changes and sets no alarms.

## The game

A schedule is also a run: **finish every block before your energy hits 0.** You start each level at 100 energy. For each block, choose a pace:

- `steady` — finish the block for `work x 10` points (later blocks pay a rising bonus). Drain is `4 + work/5`, plus 3 per block already done, plus 1 per level above the first.
- `sprint` — finish it harder for `work x 15 + 50` points, at 6 + `work/10` extra drain.
- `recover` — buy back `12 + break` energy before a block, at a points penalty that rises with each use (40, then 80, then 120). At most three recovers per level, never at full energy, and never free or part-paid: the penalty must be payable in full from this level's points (banked score is never spent), so sprint first if you cannot afford it.

Between blocks the scheduled break restores energy equal to its minutes, so a sustainable plan (like the example) coasts while a brutal one (try `focus 09:00 180 0 12`) burns out. Every third block is a distraction surge (every second block from level 8): +6 drain, warned about in advance. `DANGER` warnings flag a steady or sprint block that would burn you out — a surge never masks them — and low energy. The view always shows the goal, level, blocks done, an energy bar, score, recovers/hints used, and the next block's steady/sprint drains.

Hitting 0 energy before the last block is a **burnout — you lose**; `restart` retries the plan and `undo` takes back the last block. Finishing the last block on empty still **wins**, with a bonus of 5 points per energy left plus 100 per level (minus any hint debt below). Winning unlocks `next`: the next level adds a block (up to 12, then longer blocks, then shorter breaks; level 9999 is the top) and carries your score over, banked so `restart` only replays the current level, preserving the plan, level and banked score. Grades run C to S against par (`blocks x work x 10`): plain steady play grades about A on the example, S needs sustained sprinting. `hint` reads the position and suggests a move; a tactical hint is paid — 25 points off the win bonus, at most three per level, never free even at score 0 — and undoing past it does not refund it (idle/won/lost navigation hints are free). Locked or pointless moves (`next` before a win, `recover` at full energy or without the points to pay, a fourth hint, playing after a burnout, extra words after a move) are rejected with feedback and leave the save untouched.

The view ends with a fixed button row for host controls, text boxes and terminals:

```text
Buttons: [steady] [sprint] [recover] [hint] [next] [restart] [undo] [example] [reset]
```

Capitals and bracketed labels (`STEADY`, `[Sprint]`, `Focus 09:00 25 5 4`) work verbatim, and arrow and word aliases are canonicalised to those commands before anything is recorded: `right`/`d`/`work`/`done` = `steady`, `up`/`w`/`push`/`rush` = `sprint`, `down`/`s`/`rest`/`break` = `recover`, `left`/`a`/`back` = `undo`, `tip`/`tips` = `hint`, `retry`/`again`/`replay` = `restart`, `level` = `next`. Every accepted move is recorded in the workspace like a schedule, so `undo`/`redo`, history and presets step through moves too.

The web, world and line hosts share the same pure Roc logic. Use `example` to load the sample or `reset` to clear it. A snapshot of a fresh schedule is the legacy command (`focus 09:00 25 5 4`); mid-game it appends the run state, e.g. `focus 09:00 25 5 4 game 2 89 525 0 1 0` (blocks done, energy, score, banked score, level, recovers used), plus a trailing hints-used word once a paid hint has been taken, and restoring either form resumes exactly there. Saved states that could not have been reached (forged score/banked points, a non-pristine block 1) are rejected. Rejected inputs retain the last good save.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Platforms and build

Declared in `app.toml` (`id = "focus-blocks"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/focus-blocks"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/focus-blocks-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc:37` returns `wants = |_model| "{}"`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Build & test:** From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/focus-blocks/core/main.roc  # 22 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/focus-blocks/program/build.sh   # outputs program/focus-blocks.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/focus-blocks/web/build.sh       # outputs web/focus-blocks-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/focus-blocks/stdio/build.sh     # outputs stdio/focus-blocks-stdio
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`core/App.roc:37`)**: returns `wants = |_model| "{}"`
  per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching
  [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
