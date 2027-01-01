# Wallpaper Rolls

Estimate whole wallpaper rolls for a wall from its dimensions, the roll size, the pattern repeat and the area of doors and windows.

Enter `roll 14 2.4 0.53 10.05 0.53 1.5` in a line-based host: 14 m of wall at 2.4 m high, 0.53 m wide rolls 10.05 m long, one 0.53 m pattern repeat and a 1.5 sq m window. That wall is 33.60 sq m, windows leave 32.10 sq m, and at 5.3265 sq m per roll the area alone needs 7 rolls. Cutting drops is stricter: ceil(14 / 0.53) = 27 drops, each 2.4 + 0.53 = 2.93 m tall to line the pattern up at every seam, so 79.11 m of strip at 10.05 m per roll needs 8 rolls. The plan buys the larger count, 8 rolls, covering 42.61 sq m and leaving 10.51 sq m.

All lengths are metres and the opening area is square metres, each from 0.01 to 9999.99 with at most two decimal places. The pattern repeat is 0 for an unpatterned paper and may be as large as 1000.00. The arithmetic is exact: lengths and areas stay in fixed-point integers, so no step passes through floating point.

The strip reading counts ceil(wall length / roll width) drops, each as tall as the wall plus one pattern repeat, and divides that strip length by the roll length. The area reading divides the deducted wall area by the roll area. Buying the larger count keeps dropped openings from claiming fewer rolls than the strips still need. Coverage displayed is square metres to two decimals.

`example` shows the figures above and `reset` clears the plan. A rejected command leaves the previous plan in place, and a snapshot is the most recent valid command in normalised form. The WebAssembly, world, stdio and line hosts run the same Roc logic, and the app uses no network services.

## Oracle

`apps/wallpaper-rolls/core/App.roc` carries the hand-computed expectations, and `test-web.mjs` recomputes rolls, covered area and leftover with its own reference implementation over the built WASM.

## Platforms and build

`app.toml` (`id = "wallpaper-rolls"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/wallpaper-rolls`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/wallpaper-rolls-web.wasm"` (`core/App.roc` implements `wants = |_model| "{}"` and defines 42 inline `expect` checks).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Arcade pass (2026-12-24, lane TX)

Added an arcade-quarter challenge mode that leaves the calculator and legacy snapshots untouched while inactive. Type `challenge` to start 5 escalating rooms: each room gives the wall length and height, the roll width and length, the pattern repeat and the opening area exactly as the calculator models them, and you enter the exact whole rolls to buy with `answer <rolls>`. It reuses the calculator's own readings — strips of ceil(wall length / roll width) drops, each one repeat taller than the wall, against the deducted wall area over the roll area, buying the larger count. A correct answer scores +100 plus a 20-point escalation bonus per room (700 for a clean set); a wrong answer costs one of 3 lives and says whether you named too many or too few rolls, with a DANGER warning at 1 life. Clearing all 5 rooms shows a win banner and a grade (S/A/B/C/D); running out of lives shows a game-over banner and reveals the room's rolls. `hint` costs 25 points (once per room, floored at a score of 0) and reveals the strips/area intermediate: the drop count and total strip length, plus the area to cover and the area per roll. After a win or loss, `next` banks your score and starts a harder set with every wall 0.53 m longer, 0.05 m higher and 0.25 sq m more openings per set. The view always shows a goal line and a `[Challenge] [Hint] [Next] [Example] [Help] [Reset]` button row. Challenge commands bypass the calculator calculation, and `roll` calculations (or `example`) mid-challenge preserve the challenge state. Snapshots encode challenge state only while a challenge is active (a `;ch1 ...` suffix after the roll command, or the `ch1 ...` form alone when no calculation is underneath); inactive snapshots are byte-identical to the legacy format. Inline `expect` checks in `core/App.roc` now number 33.

Second pass (lane UL tranche DH): during a room a bare number (e.g. `7`) answers it, while outside a challenge it keeps the calculator error; `again` acts as `next` after a win or loss and otherwise starts a challenge; and the final room shows a DANGER line when the score is below S-grade win pace (score + 180 < 650). Repeating `hint` in the same room was already free.

Third pass (lane XX): the view now declares a state-aware `Buttons:` row of verbatim commands (`Buttons: [down5] [down] [up] [up5] [submit] [hint] [help]` in a room, `[next] [example] [help] [reset]` after a win/lose, `[challenge] [example] [help]` — plus `[reset]` when a plan exists — otherwise), and the same commands work typed. A room is playable button-only: `up`/`down`/`up5`/`down5` adjust the displayed guess for free (clamped at 1 and 99999, with a notice) and `submit` answers it; the guess starts each room at the previous room's answer. GOAL and grade thresholds (S 650, A 550, B 450, C 350) are always visible in a challenge, DANGER still warns at 1 life and below S pace in the final room, and a loss shows Grade: D. The calculator oracle is closed: `roll`, `example` and unknown commands are rejected with a free notice while a room is in play, and any pre-entered plan is hidden until the set ends. A hint always costs the full 25 — at a score below 25 the shortfall becomes debt taken from the next correct answer instead of a free hint. Restarting with `challenge`/`again` mid-set preserves the setup (same set, same banked total) instead of dropping back to the easy set to farm it, and `challenge` on a finished set refuses rather than discarding the unbanked score; `next`/`again` still bank and escalate (set capped at 999). The init seed now deals the rooms (seed mod 4 grows every wall by that many 0.53 m / 0.05 m steps; seed 0 is the canonical set above). Snapshots are additive: the `ch1` form gains guess, seed and hint-debt fields, legacy 10-field snapshots still restore (a floored free hint becomes debt), inactive snapshots are byte-identical, and restore now rejects unreachable forged states (correct/round mismatch, unearned points, unpaid hints, a win with no lives, banked totals no set paid). Inline `expect` checks then numbered 38, including button-only win and lose paths played to completion; `test-web.mjs` plays both over the WASM as well.

Fourth pass (lane ZN tranche IJ): a wrong answer now costs 25 points as well as a life (debt when the score cannot cover it, taken from later correct answers in whole 25s with any remainder carrying), so grades run S/A/B/C/D/F (650/550/450/350/200) with every grade reachable and a loss graded by its partial score instead of a fixed D. A loss eases rather than escalates: `next`/`again` after a loss or `quit` retries the same set with the partial score unbanked (banking it would let room 1 be farmed), debt kept and 25 retry debt after a full loss; only a win banks and escalates. Restarting mid-set with `challenge`/`again`, `reset`, or `quit` no longer wipes spent lives, hints or debt back to a farmable fresh seat - banked score and debt survive and a 25 restart fee is charged once any progress has been made (a fresh set restarts free); `quit` forfeits the set and unlocks the calculator, and the in-room button row gains `[quit]`. Junk or extra-word commands (including `help`/`example`/`reset`/`quit` with extra words) are loud `ERROR:` rejections that change no state. Snapshot validation tightened to reachable states - banked score only from sets before the one in play, banked/debt in 25s, and spent lives/current hint must show as paid in current-form snapshots - while legacy 10-field snapshots still restore. Inline `expect` checks now number 42; `test-web.mjs` also plays the lose-then-retry path.

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "wallpaper-rolls"`, `name = "Wallpaper Rolls"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/wallpaper-rolls"`, `wasm_bundle = "web/wallpaper-rolls-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `core/App.roc:89-90` (`wants : Model -> Str` / `wants = |_model| "{}"`; see [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/wallpaper-rolls/core/main.roc` (42 inline `expect` checks in `core/App.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/wallpaper-rolls/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/wallpaper-rolls/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/wallpaper-rolls/stdio/build.sh`
  - `node pkgs/id/apps/wallpaper-rolls/test-web.mjs`

## Host ABI & Platform Contracts

See [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) ([`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) for the shared host ABI and capability-request contracts. All three standalone `build.sh` scripts reject arguments with exit `2`.

- **`program/main.roc` (`roc-world`, line 10):** Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = App.program` (`core/App.roc:27-37`, `Panel.keep_status` over `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`). Built by standalone `program/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`) to `program/wallpaper-rolls.wasm`.
- **`web/main.roc` (`roc-web-wasm`, line 10):** Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = App.program`. Built by standalone `web/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip` & `validate`, and `wasm_size_budget`) to `web/wallpaper-rolls-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`, line 10):** Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) with `program = App.stdio_program` (`core/App.roc:39-48`). Built by standalone `stdio/build.sh` (`--target=x64musl`) to `stdio/wallpaper-rolls-stdio`.
- **Semantic-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "semantic"` and `line_mode = true`.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T08:58:45Z` / `2026-12-31T02:58:45-06:00` (base commit `9a8b46087cbdbc8a413aa1f911cad5c0e6705d3d`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "wallpaper-rolls"`, `name = "Wallpaper Rolls"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/wallpaper-rolls"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/wallpaper-rolls-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`core/App.roc`, 1,414 lines; 42 inline `expect` checks at `L823-1405`):** `title = "Wallpaper Rolls"` and `app_id = "wallpaper-rolls"` (`L85-86`), `wants = |_model| "{}"` (`L89-90`), `records` (`L110-111`), `web/build.sh` emits `wallpaper-rolls-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).
