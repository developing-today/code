# Pairs Parlor

Solo arcade: you are Rose, the CPU plays Teal with a memory of every card you have revealed, so a miss that exposes a mate is punished. Remember the six pairs of calling cards and claim the most before the salon closes. Rose opens.

Move with `w`, `a`, `s`, `d` (or arrows); the cursor wraps within each row and column. Press `x` (or enter/space) to flip a hidden card, then choose a second. Identical cards pay points (100 plus 25 per streak step, points break a pairs tie) and give another turn; their spaces stay empty. After a miss both faces remain visible until `x` hands over. The CPU replies at once and chains its own matches. The view's `Buttons:` row lists the verbatim lowercase commands that fire in the current state; junk or inapplicable input is a loud `ERROR` and changes nothing.

`hint` names only the mate cell of your pick (or of the card under the cursor), never a face. Hints are capped per deal (3/2/1/0/0 by level) and each adds priced debt (capped at 9, docking score and grade) that survives `reset`, `quit`, `next`, and restore. `quit` forfeits to Teal at grade F. Play ends after six pairs or the level's turn limit (36 down to 24); a win escalates the level on `next`/`reset`, a loss eases it. `reset` and `next` always deal an attempt-salted variant, never the identical layout, and escaping a started deal by `reset` adds debt. The low six seed bits select the teaching layout or a shuffled table. The game hides unrevealed faces on screen; it does not conceal the deal from someone inspecting the seed or source.

Saves are legacy P2 (byte-identical while level/attempt/debt/hints/forfeit/message are all default, so old saves still load) or P3 carrying those fields ahead of the same journal; forged header values are bounds-checked and rejected. CPU flips are not journaled: replaying your journal re-derives them deterministically.

## Platforms and build

`app.toml` declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at route `/pairs-parlor` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/pairs-parlor-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

Arcade pass (lane RJ): matched pairs pay 100 pts plus 25 per streak step (points break a pairs tie), pairs/turns-left and closing/streak warnings in view, arrows + enter/space aliases, button row in view, and `next` after a result deals the next seed. Points/streak are derived from the P2 journal on restore, so old saves still load.

Arcade-quarter second pass (lane AAP tranche JL): state-aware verbatim lowercase buttons, loud ERROR on junk/inapplicable input with zero change (CPU never moves on junk), priced capped hint debt surviving reset/quit/next/restore, quit forfeits at grade F, attempt-salted variant re-deals (escaping a started deal adds debt), win escalates / loss eases the level (turn limit and hint allowance), GOAL/DANGER/SCORE/GRADE lines, P3 snapshots with bounds-checked headers while P2 stays byte-identical at defaults, and the seed-zero solution tape removed from this README.

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "pairs-parlor"`, `name = "Pairs Parlor"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/pairs-parlor"`, `wasm_bundle = "web/pairs-parlor-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `game/Game.roc:474` (`wants = |_m| "{}"`).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/pairs-parlor/game/main.roc` (31 inline `expect` checks in `game/Game.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/pairs-parlor/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/pairs-parlor/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/pairs-parlor/stdio/build.sh`

## Host ABI & Platform Contracts

`app.toml` declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at route `/pairs-parlor` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/pairs-parlor-web.wasm"` (`game/Game.roc` returns `wants = |_m| "{}"` and includes 31 inline `expect` tests).

- **Plaza ABI v1 (`program/main.roc`, `roc-world`):** Targets [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`plaza_*`, v1: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) via [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = Game.program`. `program/build.sh` delegates to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).
- **Web Wasm ABI v1 (`web/main.roc`, `roc-web-wasm`):** Targets [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`web_*`, v1) via [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = Game.program`. `web/build.sh` delegates to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh) producing `web/pairs-parlor-web.wasm`, matching `app.toml` `wasm_bundle`.
- **Native stdio (`stdio/main.roc`, `roc-stdio`):** Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)) with `program = Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc). `stdio/build.sh` delegates to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).
- **Capability & `wants` protocol:** Pure guest (`purity = "pure"`, `permissions = []` in `app.toml`); `wants = |_m| "{}"` at `game/Game.roc:474` issues no subscriptions or capability requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md). `snapshot`/`restore` (`game/Game.roc:483`–`493`) encode legacy `P2` or `P3` `utf8-text-v1` checkpoints.
- **Text-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "text"` and `line_mode = true`.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T08:58:45Z` / `2026-12-31T02:58:45-06:00` (base commit `9a8b46087cbdbc8a413aa1f911cad5c0e6705d3d`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "pairs-parlor"`, `name = "Pairs Parlor"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/pairs-parlor"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/pairs-parlor-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`game/Game.roc`, 729 lines; 31 inline `expect` checks at `L575-728`):** `program` (`L36`), `records` (`L463-464`), `wants = |_m| "{}"` (`L473-474`), and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` (`Inspect.stdio`) match declared entrypoints.
- **Doc drift fixed:** Updated stale `18 inline` `expect` count in the Host ABI section to `31 inline` to match `game/Game.roc` (`L575-728`).
- **Code-level discrepancies:** None (0 code-level drift).
