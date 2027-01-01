# Honey Run

Fly a worker bee through three shifts in the meadow. Bank honey at the moving hive before dusk ends each shift: cumulative targets of **10 honey in 48 beats**, then **24 in 44**, then **40 in 40**. Clearing the third shift harvests the run. The view always shows the **GOAL** line, course/shift/honey/score/grade, the queued beat, a **NOTICE** line explaining the last thing that happened (**ERROR** for a refusal, which changes nothing beyond that line), and a verbatim state-aware **Buttons:** row whose labels are exact typed commands — **[W] [A] [S] [D] [Hover] [Hint] [Tick] [Reset]** while flying (no dead [Next]; [Hint] also disappears once the hint budget is spent), **[Hint] [Next] [Reset]** once the run has ended.

- **W A S D** move one cell. **X** hovers. The bee also hovers when no new command arrives. Capitals, button labels (`[W]`, `[Hover]`, …), arrows (↑ ← ↓ →) and words (`up`/`north`, `left`/`west`, `down`/`south`, `right`/`east`, `hover`/`wait`) all canonicalise to the same queued beat before anything reaches the tape; unknown commands answer with an ERROR instead of silence and change no state beyond the feedback line.
- Land on fresh flowers (*) to collect 1, then 2, then 3 pollen and so on — a chain of _n_ blooms is worth _n(n+1)/2_. Four flowers yield 10, five yield 15. Leaving and revisiting any picked bloom (-) breaks the chain and empties your load. Hovering in place is safe.
- You have **3 hearts** for the whole run; they do not refill between shifts. Sharing a wasp's (!) landing cell drops your load and costs a heart. Losing the last heart ends the run **stung**. Banked honey stays safe.
- Shift 1 has one wasp pair patrolling rows 3 and 6. From shift 2 a **second wasp pair** joins the same rows, offset half a patrol cycle, so both rows carry two wasps.
- Meet the hive (H) anywhere on the rail. It shifts every other beat on shifts 1–2 and **every beat on shift 3**. You can wait for it. Docking (@) banks all pollen as honey and refreshes the flowers; docking empty, bumping the meadow edge, banking, reaching the target load, losing a heart and every ending each get their own NOTICE line.
- A deposit that reaches the shift target clears the shift: the bee and blooms reset, the clock restarts, and honey and hearts carry over. Running out of beats first ends the run at **dusk**.
- **DANGER** lines warn about the beat about to happen: a wasp sharing your queued landing cell next beat, a spent bloom or the meadow edge ahead, dusk within three beats, or your last heart. The rail also marks the hive's next-beat cell (`h`), and a persistent **READY** line prompts you to dock at `h` as soon as carried pollen plus banked honey reaches the shift target.
- **Hint** queues one greedy beat and explains it: toward the nearest fresh bloom, or toward the hive when the carried chain already reaches the target, dusk is close, or no fresh bloom remains — penalising landing cells a wasp reaches next beat, spent blooms and edge bumps. Hints are a scarce oracle, not an autopilot (hint+tick used to win hands-free): **at most 9 per run, each costing 10 points**, shown in the view and the hint NOTICE. Repeating Hint for the already-queued beat is refused uncharged, a 10th distinct hint is an ERROR with no state change, and the [Hint] button disappears when the budget is spent. After the run ends, Hint points at Next and Reset instead and is free.
- **Next** (`new`) is gated while a run is live — typed anyway it answers ERROR and changes nothing, and it is not offered as a button then — and once the run ends (harvested, stung or dusk) it starts the **next meadow** (course seed + 1, wrapping 9 → 0; courses 0–9 phase-shift the wasp patrols and hive travel, odd courses mirror the hive, and courses 0/1 keep their exact legacy phases). **Reset** (`restart`) replays the same course, preserving the setup. Moving after the run ends answers with an ERROR pointing at Next/Reset.

Each honey scores 10 points. Clearing a shift also banks a bonus of 2 points per unused beat, and each hint costs 10, so score is `max(0, 10 × honey + bonus − 10 × hints)`. The **S–F grade** on net score (S ≥ 570, A ≥ 500, B ≥ 430, C ≥ 340, D ≥ 220, E ≥ 100, else F) is shown in the header and ending NOTICE, provisional while flying; a lost run (stung/dusk) is capped at C however much it banked. The clock runs at 460 ms per beat on shift 1, 400 ms on shift 2 and 340 ms on shift 3; it pauses between shifts until your next command, and a clock tick leaves a paused shift idle. A manual **Tick** (`step`) steps the queued beat and starts a paused shift by hovering, so a line host can play beat by beat. Odd courses mirror hive travel and every course phase-shifts the patrols. The latest command wins. Leading/trailing whitespace is trimmed; non-clock commands over 512 bytes answer with an ERROR instead of silence (`time.tick` payloads are checked before the 512-byte cap).

In this solo seed-zero route each character is one beat (`.` hovers): `wddwwaaww...` clears shift 1 in 12 beats with 10 honey, a 72-point bonus and 172 points. A full winning run is `wddwwaawwdwddsdwwwaaawwwddsdwwwaaawwx` — 37 beats, 40 honey, 190 bonus, 590 points, all 3 hearts intact. The same win works pressing the button labels (`[W]`, `[D]`, …, `[Hover]`) with `[Tick]` after each.

The H3 checkpoint stores the course, pending command, a one-character alert code (the feedback line is derived from it, so restore rebuilds the exact NOTICE/ERROR), the hints-used digit and one byte per beat across all three shifts (at most 132 beats; restore accepts up to 140 characters and validates reachable state, including where the bee must be standing for bank/empty-dock/sting/spent-bloom/edge-bump alerts). Legacy H2 checkpoints (no hints digit; hints restore as 0 used) and H1 checkpoints (no alert code; alert taken from the replayed tape) still restore, validated against their own formats, and re-snapshot as H3. Legacy single-shift tapes replay under the three-shift rules: the old 12-beat harvest route now clears shift 1 and continues into shift 2 instead of ending the game.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/honey-run/app.toml` (`id = "honey-run"`, `name = "Honey Run"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/honey-run"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/honey-run-web.wasm"`)
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` returns `{"v":1,"subscribe":["time.tick:460"],"requests":[]}` on shift 1 while active — 400 on shift 2, 340 on shift 3 — and `"{}"` before the first command of a shift or after completion)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (`Game.program` exports `init`, `update`, `view`, `layout`, `records` with `honey`/`stage`/`hearts`/`ticks`/`score`/`grade`/`hints`/`app_result`, `wants`, `snapshot`, and `restore`; 51 `expect` checks via `roc test pkgs/id/apps/honey-run/game/main.roc`)

## Host ABI & Platform Contracts

- **Specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Entrypoints:**
  - `program/main.roc` binds `Game.program` against [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` binds `Game.program` against [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc).
  - `stdio/main.roc` wraps `Game.program` with `Inspect.stdio(Game.program)` from [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Capability Wants:** `game/Game.roc` (lines 539–542) emits `{"v":1,"subscribe":["time.tick:<ms>"],"requests":[]}` (`460` / `400` / `340` ms by shift) while `m.phase == "in_progress"` and the shift has started, and `"{}"` otherwise, matching `permissions = ["time.tick"]` in `app.toml`.

- **Manifest Census (`app.toml:22-23`)**: audited against [`../../scripts/roc_app_census.py`](../../scripts/roc_app_census.py) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) (`purity = "impure"`, `permissions = ["time.tick"]`, matching `wants` at `game/Game.roc:540-542` and 51 inline `expect` checks); run `python3 pkgs/id/scripts/roc_app_census.py` from the repository root to re-verify.

## Build & Test

`program/build.sh`, `web/build.sh`, and `stdio/build.sh` accept no arguments (exiting with status `2` on unexpected arguments) and delegate to `../../scripts/build-midway.sh`. From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/honey-run/game/main.roc
bash apps/honey-run/program/build.sh
bash apps/honey-run/web/build.sh
bash apps/honey-run/stdio/build.sh
```

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (915 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and Midway build wrappers (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) at base commit `53be748209f8` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "honey-run"`, `name = "Honey Run"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/honey-run"`.
- **Platforms & bundle:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/honey-run-web.wasm"`.
- **Purity, capabilities & source anchors:** `purity = "impure"` and `permissions = ["time.tick"]` match `wants` (`game/Game.roc:539-542`, emitting `{"v":1,"subscribe":["time.tick:<beat_ms>"],"requests":[]}` while active and `"{}"` otherwise), with `Game.program` (`48`), `records` (`470-475`, emitting `"app_id":"honey-run"`), `layout` (`536-537`), `snapshot` (`555`), `restore` (`640`), and `51` inline `expect` checks (`716-909`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app honey-run` alongside `roc test pkgs/id/apps/honey-run/game/main.roc`.
