# Stair Stringer Calculator

Enter `calc` followed by the total rise in millimetres, the step count and the going in millimetres: `calc <total rise mm> <steps> <going mm>`. The app reports the per-step rise (total rise divided by steps), the total run (going times one fewer than the step count, since the top step is the landing), the stringer length (the hypotenuse of total rise and total run, rounded to the nearest millimetre), and the comfort value 2R + G against the usual 600 to 650 mm range.

The total rise must divide evenly by the step count so every step is identical. Total rise 100 to 10,000 mm, steps 2 to 100, going 100 to 600 mm. Invalid entries leave the previous plan intact and name the problem: which field is out of range, a missing/extra argument, an unknown command, or a total rise that does not divide evenly by the step count.

## Challenge

Type `challenge` (aliases `play`, `game`, `retry`) to start an eight-round arcade game drawn from the calculator's own math, escalating from riser height and step/tread counts through the 2R+G comfort rule, total run and an exact stringer length, then reversing comfort and run to recover the going. The dimensions shift with the level and with a seeded variant, and the variant advances on every retry, restart and quit, so memorised answers do not replay for score. Answer each round with a bare number or `answer <n>` (alias `guess <n>`; an exact integer, in millimetres where the prompt says so — a non-numeric answer is named and leaves the round open), then type `next` (aliases `go`, `continue`) to advance — skipping an unanswered round is not allowed. Correct answers earn 100–450 points by round plus a streak bonus of 25 points per consecutive win; a wrong answer costs 50 points and one of three lives, with a `DANGER` warning on the last life. `hint` (alias `clue`) costs 30 points once per round (repeat hints in the same round are already paid) and gives the formula plus a range containing the answer. Any charge the unbanked score cannot pay — hint, wrong-answer penalty, takeback — becomes debt: earnings and banking pay debt first, and debt survives restart, retry, quit and level-up, so no reset path refunds a hint or a miss. `bank` (aliases `cash`, `cashout`) pays any debt, then locks the rest into a banked total that penalties and hints cannot touch and that carries across runs, alongside a best total; `takeback` (alias `take-back`) undoes your last answer — restoring score, streak, wins, lives and the pre-answer debt, even reviving a finished run — for 25 points, twice per run, but not after `next` or `bank`. Finishing with at least five wins is a `WIN`, anything else `GAME OVER (LOSE)`, with a grade from S (eight wins) to F. After game over, `next` banks any unbanked score (after debt) and starts a harder run at the next level — larger dimensions and 25 extra points per round, with level 9 the cap (a fresh master run with new dimensions, named as such) — while `challenge` retries at level 1 with new dimensions; mid-run `challenge` refuses by name so a stray press cannot wipe a score, and `restart` (alias `abandon`) or `quit` is the explicit abandon, keeping banked points and debt plus an abandon charge re-charging the run's hints and misses. While a run is live the calculator, workspace, `example` and worked-number help are locked by name and the plan is masked in the view, so nothing can compute the current round; they unlock when the run ends. The view shows a goal/score/banked/best/debt line and a state-aware `Buttons:` row whose entries are exact typed commands, every one giving named feedback in the state that declares it. Snapshots round-trip an in-progress challenge (including first-pass `ss2` and 19-word `ss3` envelopes) while legacy `calc ...` snapshots restore exactly as before, and decoding only accepts reachable states — capped score/banked/best/debt and consistent wins/streak/lives/takeback bookkeeping — so forged totals fall back to the initial state.

## Workspace & ASCII Diagram

This `featured` utility includes `id-utility-kit` workspace support:

- Built-in stair presets: `templates`, `template <name>` (`deck`, `storey`, `compact`, `garden`, `attic`, `tall`)
- Saved presets: `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`
- History & undo/redo: `history`, `history clear`, `undo`, `redo`
- Pin & side-by-side compare: `pin a`, `pin b`, `pin a <seq>`, `pin b <seq>`, `pin clear`, `compare`
- Escape-free ASCII stair profile diagram (`<= 78` cols): `diagram` (alias `ascii`)
- Exports: `export csv`, `export md`, `export json`, `export graph`

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. Declared in `app.toml` (`id = "stair-stringer"`, `name = "Stair Stringer Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, route `/stair-stringer`, `wasm_bundle = "web/stair-stringer-web.wasm"`): `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `core/App.roc:97`; 43 inline `expect` checks). A host can save the canonical snapshot string, which restores strictly and falls back to the initial state on malformed input.

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/stair-stringer/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/stair-stringer/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stair-stringer/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stair-stringer/stdio/build.sh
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
- **Capabilities & Callbacks (`core/App.roc`)**: declares `wants = |_model| "{}"`
  (`core/App.roc:96-97`), matching `purity = "pure"` and `permissions = []`
  in `app.toml` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol);
  exports `program` (`L20`), `stdio_program` (`L27`), `layout` (`L112-113`),
  `records` (`L118-119`), `snapshot` (`L543-544`), and `restore` (`L562-563`).

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "stair-stringer"`, `name = "Stair Stringer Calculator"`, `version = "0.1.0"`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/stair-stringer-web.wasm"`, `purity = "pure"`, `permissions = []`), `core/App.roc` (`program` at `core/App.roc:10-20`, `stdio_program` at `L22-27`, `wants = |_model| "{}"` at `L96-97`, `layout` at `L112-113`, `records` at `L118-119`, `snapshot` at `L543-544`, `restore` at `L562-563`, and 43 inline `expect` checks), and `program/` / `web/` / `stdio/` build scripts.
- **Census & scheduled CI:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
