# Joust Flap

Flap your mount (`P`) around a lava arena and knock enemy riders (`E`) off theirs. The view declares one verbatim button row per phase — `Buttons: [Left] [Flap] [Right] [Brake] [Hint] [Pause] [Help] [Quit] [Reset]` in play, `[Resume] [Hint] [Help] [Quit] [Reset]` while paused, `[Continue] [Rematch] [Retry] [Help] [Quit] [Reset]` after a win and `[Retry] [Rematch] [Help] [Reset]` after a loss — and every label works exactly as written in the deck, the text box and the Quake terminal. The same moves answer to F, W, space, `up` or `flap` (flap), A/D or `left`/`right` (steer, up to two speeds each way), S, `down` or `brake` (brake to a stop and dive in one key), H/`hint`, and Q/`quit`/`forfeit`, in any capitalisation. `GOAL:`, `DANGER:`, `SCORE:` and `GRADE:` lines are always on screen; the danger line warns about the reaching lava troll, flying low over lava, an egg about to hatch, a rider overhead or your last life. Junk or out-of-phase input is a loud `ERROR:` and changes no game state. `Hint` is priced: each press shows state-aware advice for 40 beats and adds 250 to a debt (cap 1000) that is subtracted from the score for the grade and survives Reset, Quit and restore, so it cannot be farmed away. `Quit` forfeits the run. Gravity pulls every rider down a little faster each beat; a flap pushes back up. Riders pass up through the ledges (`=`) and land on them from above. The arena wraps from one side to the other. Falling into the lava (`~`) costs a life.

When two riders meet, the higher one by at least half a cell wins: an enemy you hit from above drops an egg (`o`) and you score 500. Hit one from below and you lose a life; meet level and you both bounce away. Eggs fall to the nearest ledge and hatch into a new rider after 40 beats, so touch them first for 250 more. From wave 2, the lava troll (`^`) reaches up for 10 beats in every 60 and grabs you if you fly low over the lava.

Wave 1 has two riders, wave 2 three and wave 3 four faster ones. Clearing a wave scores 1000; clear all three to win. You have three lives (at the starting level) and a short shield after each one is lost. Winning offers `[Continue]` (`c`/`continue`/`next`) into endless waves: eggs hatch faster, the lava troll reaches longer, and every second endless wave pays an extra life (max five). After a win or a loss, `[Retry]`/`reset` replays the same seed and `[Rematch]` (`rematch`/`again`, or `next` after a loss) deals the next seed, so neither ending is a dead end. The next run after a win escalates a level (cap +3: two lives, faster riders and hatching, the troll reaches earlier); after a loss or forfeit it eases a level (floor −2: more lives, slower riders and hatching, the troll reaches later). A mid-run Reset keeps the level and the hint debt.

Enemy flaps and turns come from one stream seeded by the run, so the same seed and keys always replay the same fight. The first key starts the beat, one every 150 ms; `p`/`pause`/`resume` pauses and resumes (movement while paused is refused with an ERROR), `help`/`?` toggles controls help, and in the terminal, enter `tick` for one beat. Saves replay at most 2,400 inputs, beats and hint/forfeit keys included. Legacy `JF1`/`JF2` saves still restore (`JF2` preserves paused state), a fresh run still snapshots to the same legacy bytes, and an additive `JF3` header is used only when carried hint debt or a non-zero level must survive; forged headers outside their bounds restore to a fresh game.

## Platforms and build

`app.toml` (`id = "joust-flap"`, `name = "Joust Flap"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "platform"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/joust-flap`) declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/joust-flap-web.wasm"`. In `game/Game.roc` (39 inline `expect` tests), `wants` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 150)` (`time.tick:150` while a run is active and unpaused).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "joust-flap"`, `name = "Joust Flap"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "platform"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/joust-flap"`, `wasm_bundle = "web/joust-flap-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`; verified against `game/Game.roc:481` (`wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 150)`).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/joust-flap/game/main.roc` (39 inline `expect` checks in `game/Game.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/joust-flap/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/joust-flap/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/joust-flap/stdio/build.sh`
  - `node pkgs/id/apps/joust-flap/test-web.mjs`

## Host ABI & Platform Contracts

`app.toml` (`id = "joust-flap"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "platform"]`, web route `/joust-flap`) declares `roc-world`, `roc-web-wasm`, and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`, and `wasm_bundle = "web/joust-flap-web.wasm"`. In `game/Game.roc`, `wants` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 150)` (`time.tick:150` while a run is active and unpaused).

- **Plaza ABI v1 (`program/main.roc`, `roc-world`):** Targets [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`plaza_*`, v1: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) via [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = Game.program`. `program/build.sh` delegates to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).
- **Web Wasm ABI v1 (`web/main.roc`, `roc-web-wasm`):** Targets [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`web_*`, v1) via [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = Game.program`. `web/build.sh` delegates to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh) producing `web/joust-flap-web.wasm`, matching `app.toml` `wasm_bundle`.
- **Native stdio (`stdio/main.roc`, `roc-stdio`):** Targets the native `x64musl` 3-callback stdio platform in [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)) with `program = Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc). `stdio/build.sh` delegates to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).
- **Capability & `wants` protocol:** Impure guest (`purity = "impure"`, `permissions = ["time.tick"]` in `app.toml`); `wants` at `game/Game.roc:481` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 150)` (`time.tick:150` while a run is active and unpaused) under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md). `snapshot`/`restore` (`game/Game.roc:619`–`636`) encode `JF1`/`JF2`/`JF3` `utf8-text-v1` checkpoints.

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T15:17:43Z` (`2027-01-01T09:17:43-06:00`)
- **Base commit:** `52da781aba13df523821cee80aabba60da4c92a2`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T15:17:43Z|2027-01-01T09:17:43-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `game/Game.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "joust-flap"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "platform"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/joust-flap"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/joust-flap-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Static source verification:** 39 inline `expect` declarations in `game/Game.roc`; `wants` at lines `480-481` matches `wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, 150)`. Not compiled by producer (`compiled_by_producer: false`).
