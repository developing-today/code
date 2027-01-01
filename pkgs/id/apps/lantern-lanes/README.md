# Lantern Lanes

A ten-frame bowling match for up to four people sharing one set of controls. Choose the number of local seats with `humans` (U) and the computer skill with `skill` (V) before anyone bowls; setup locks after the first roll. Computer players fill the remaining seats. Easy picks a line and hook, Normal aims at the pocket or a side, and Hard frequently finds strikes and sweeps the remaining pins.

## Goal, danger, grade

The view always shows a `GOAL:` line (highest total after 10 frames; strike = 10 + next two rolls, spare = 10 + next one), a `DANGER:` line (gutter line, closing-frame CPU lead, tenth-frame finale, spare chance, or the standing bonus-chain warning), and a `Grade:` line. Grades are judged on the best human total after assist costs: D60 C100 B140 A180 S240. A human seat topping the card is a win (`YOU WIN` / `HUMANS WIN`), a CPU top score is `YOU LOSE`, and a tied lead is a draw.

## Controls

The declared `Buttons:` row is state-aware — it only lists controls that can succeed right now — and every label works typed exactly in the text box / terminal, in any capitalisation, alongside the single-letter keys and aliases (`bowl`/`throw`/`enter`/`space`, arrows, `players`, `difficulty`, `restart`, `rematch`, `help`/`?`). Unknown or currently-invalid controls answer with an explanatory notice and change nothing (rejections are free).

- Human turn, before play: `[left] [right] [power] [spin] [roll] [auto] [humans] [skill] [hint] [reset]` (edge aim drops `[left]`/`[right]`; `[humans]`/`[skill]` drop once play starts)
- CPU turn: `[cpu] [auto] [hint] [reset]`
- Match over: `[next] [reset] [hint]`

Use A/D or `[left]`/`[right]` to aim, W/`[power]` to cycle power 1–3, S/`[spin]` to choose straight, right or left spin, and X/`[roll]` to roll. The `+` path starts at `@` and includes drift; a `!` at the edge warns of a gutter ball. Lower power curves further but clears a narrower path.

`[hint]` and `[auto]` on a human turn are **assists: at most 3 per match in total, each costing 5 grade points** off the best human total (the raw card is untouched; the Grade line and records show raw vs effective). A paid hint names the exact recommended aim/power/spin for the strike pocket or spare sweep; `[auto]` lets the computer bowl that one ball. On CPU turns and after the match, `[hint]`/`[auto]`/`[cpu]` are free navigation. Once assists are spent they leave the Buttons row, and typing them answers with an "Assists exhausted" notice.

`[reset]` restarts the same lane with the same humans/skill setup. `[next]` (only after the match) rematches on the next lane (seed + 1) with humans kept and skill escalated by one, capped at Hard; skill can be cycled back down before the first roll of the new match.

## Read the lane

A strike needs full power and an inward hook. Aim the final `+` one space left of the headpin with right spin or one space right with left spin. Try A A W S X from a seed-zero start. A straight full-power hit on a side can set up an easy spare. Direct center hits can leave a split.

## Scorecard and snapshots

All four bowlers complete each frame in order. X is a strike and adds the next two rolls. A slash marks a spare and adds the next roll. A dash means no pins fell. Totals update as bonuses arrive. In frame ten a strike earns two extra deliveries and a spare earns one. After a strike and a partial hit, the third ball faces only the pins still standing. A perfect game scores 300. Ties for the lead are draws.

A snapshot holds the seed, seat configuration, pending shot and up to 84 committed deliveries, plus an additive `H1`–`H3` suffix when assists have been spent (absent at zero, so legacy snapshots are byte-identical and restore exactly, including legacy CPU-turn snapshots whose pending shot was the default). Restoration replays the deliveries, recomputing pinfalls, frame changes, bonus points and computer decisions; forged or non-canonical snapshots (extra rolls, CPU codes the computer never threw, `H0`/`H4+`, out-of-range setup) are rejected to a fresh seed-zero match.

## Platforms and manifest

Declared in `app.toml` (`id = "lantern-lanes"`, `name = "Lantern Lanes"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "casual"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/lantern-lanes"`):

- **Supported platforms (8):** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/lantern-lanes-web.wasm`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc:471` returns `wants = |_m| "{}"` and `game/Game.roc` includes 11 inline `expect` tests, including full win and lose completions)

## Build and test

From the repository root (remote CI is the supported verification path; `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/lantern-lanes/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-lanes/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-lanes/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/lantern-lanes/stdio/build.sh
```

## Host ABI & Platform Contracts

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), and the living host specifications:

- **Core entrypoint & wants:** [`game/Game.roc`](game/Game.roc) exports the 8-field `Game.program` record (lines 17–27: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) with `wants = |_m| "{}"` (line 471) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **Host adapters:** [`program/main.roc`](program/main.roc) ([`roc-world/platform.roc`](../../examples/roc-world/platform.roc), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)) and [`web/main.roc`](web/main.roc) ([`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), output `web/lantern-lanes-web.wasm`) bind `Game.program` directly; [`stdio/main.roc`](stdio/main.roc) ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) binds `Inspect.stdio(Game.program)` via [`id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc).
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/lantern-lanes"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) serve the same deterministic `text` surface (`line_mode = true`), backed by 11 inline `expect` tests in [`game/Game.roc`](game/Game.roc).

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T16:54:45Z` (`2027-01-01T10:54:45-06:00`)
- **Base commit:** `0926a7254c4cee3b539667636d8691be7a474d4f`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T16:54:45Z|2027-01-01T10:54:45-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `game/Game.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "lantern-lanes"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "casual"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/lantern-lanes"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/lantern-lanes-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Static source verification:** 11 inline `expect` declarations in `game/Game.roc`; `wants` at lines `471` matches `wants = |_m| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
