# Bomber Arena

Duel the computer rival (`R`) in an 11 by 9 arena. Solid walls (`#`) stand on the border and on every second cell inside it; soft blocks (`+`) fill much of the rest. The view always shows the goal: catch `R` in a bomb blast before beat 300, and stay out of every blast line yourself.

W, A, S and D (or the arrow keys / direction words) queue a step for the next beat, X or Space queues a bomb, and Wait queues standing still; the last queued command before a beat counts, and the status line shows what is queued. Both sides act on every beat at once: bombs are dropped first, then both step. Buttons, keyboard and the text box all drive the same commands: input is case-insensitive, bracketed button labels like `[Bomb]` work, and aliases are canonicalised before they reach the tape, so every spelling records identically. The `Buttons: [...]` row is state-aware — it only offers commands that would do something right now (open directions, `[bomb]` while under the cap, `[level]` before the duel starts, `[resume]`/`[quit]` while paused, `[next]`/`[reset]` once it ends) and every label is the exact lowercase command token, verbatim for the text box, the default-controls deck and the Quake terminal. Anything rejected — unknown or extra words (`reset junk` never wipes a run), a blocked step, a bomb over the cap, acting while paused or after the duel, undo (there is none) — is answered with an `ERROR:` notice saying why and changes nothing at all: no beat, intent, score, phase or snapshot change, so junk cannot fill the tape. `quit` (or `q`/`forfeit`) forfeits a started duel, even while paused. The view always shows `GOAL:`, `SCORE:`/`GRADE:` and `DANGER:` lines; the seed is no longer printed, so the hidden drops cannot be looked up from the header.

A bomb (`o`) bursts on the third beat after it lands, in a cross as far as its reach: each arm stops at a wall and at the first soft block, which it breaks. Broken blocks can leave an extra bomb (`b`), letting you have one more bomb down at a time, or an extra cell of reach (`r`). A burst sets off any other bomb it reaches on the same beat. Standing in a blast line raises a DANGER warning naming the beats until it bursts. Catch the rival in a blast (`*`) to win; get caught yourself, or last 300 beats without a win, and you lose. Either way you get a grade (S/A/B/C for a win by score, C/D/F for a loss by blocks cleared). Winning escalates: Next moves to the next seed a level harder and Reset replays the seed a level up. Losing, quitting or abandoning a started duel with Reset eases a level down instead (abandoning also adds debt), so a replay is never identical for free.

The rival runs from any blast line it stands in, drops a bomb when you are in its line or it is next to a soft block, but only when a safe cell is close enough to reach in time, and otherwise walks towards you or the nearest soft block. It acts on every beat on Hard, two beats in three on Normal and every other beat on Easy, and it escalates as a duel drags: from beat 100 it surges one cadence step faster, and from beat 200 another, whatever the level (the status line shows the surge). Level (V) before the first move picks Easy/Normal/Hard; once the duel starts the level is locked. The arena and what each block hides come from a stream seeded by the run, so the same inputs always replay the same duel.

Each broken block earns 10 points; catching the rival adds a level-scaled bonus (250 on Easy, 500 on Normal, 750 on Hard, so easing down cannot farm a grade) plus a point for every beat left. Hint (H) suggests a move worked out only from what the board already shows — never the hidden drops — and costs 30 points, charged as debt if taken before you have earned it, with at most three hints including carried debt: the debt and the spent cap survive Reset, Quit, Next, level changes and restore, so hints can never be farmed for free by restarting. The first queued step, bomb or wait starts the beat, one every 250 ms; Pause (P) halts it and Resume restarts it, and in the terminal `tick` advances one beat. Saves replay at most 1000 inputs, beats included; the tape alphabet only grew additively (wait, hint, quit `q`, carried-debt `k` prefix markers and legacy one-byte rejection notices), fresh snapshots are byte-identical to before, and older snapshots still restore byte-identically. Forged tapes — carried debt mid-duel, quit before the start, a fourth hint — fail the snapshot check and restore as a fresh game.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `bomber-arena` (`id = "bomber-arena"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/bomber-arena"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `wasm_bundle = "web/bomber-arena-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc:622-623` calls `RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !(paused(m)), 250)`, subscribing to `time.tick:250` after the first queued step, bomb or wait while `m.phase == "in_progress"` and not paused (45 inline `expect` checks in `game/Game.roc`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Host ABI & platform contracts:**
  - `program/main.roc`: binds `Game.program` against [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  - `web/main.roc`: binds `Game.program` against [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)
  - `stdio/main.roc`: binds `Inspect.stdio(Game.program)` via `id-midway-kit` against [`roc-stdio/README.md`](../../examples/roc-stdio/README.md)

Verify and build each target from the repository root inside `nix develop ./pkgs/id`:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/bomber-arena/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bomber-arena/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bomber-arena/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bomber-arena/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/bomber-arena/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/bomber-arena/game/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app bomber-arena
nix develop ./pkgs/id --command bash pkgs/id/apps/bomber-arena/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bomber-arena/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bomber-arena/stdio/build.sh
```

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "bomber-arena"`, `name = "Bomber Arena"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/bomber-arena"`.
- **Platforms & purity:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bomber-arena-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source anchors:** `Game.program` (`game/Game.roc:60-70`), `wants` via `RocCap.beat_subscription` (`622-623`), `layout` (`801-802`), `records` (`804-805`), `snapshot` (`855-856`), `restore` (`858-859`), and `45` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app bomber-arena` alongside the `roc check` and `roc test` commands above.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T07:03:16Z` / `2026-12-31T01:03:16-06:00` (base commit `add19d45c13c16ecfbf74714e78abe1a17db550d`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "bomber-arena"`, `name = "Bomber Arena"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/bomber-arena"`, 3 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bomber-arena-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Source parity (`game/Game.roc`, 1004 lines; 45 inline `expect` checks at `L868-1004`):** `import lib.RocCap` (`L1`), `wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !(paused(m)), 250)` (`L622-623`, tested at `L893`, `L899`, `L934`), `records` (`L804-805`), and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
