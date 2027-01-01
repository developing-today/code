# Pebble Sow

Solo arcade mancala. You are **A** on the bottom row, banking on the right; the CPU plays **B** along the top toward the left bank and replies immediately, bonus turns included. Twelve pebbles start two to a pool. Collect the most pebbles in your bank.

## Controls

The view always ends with a state-appropriate button row, and every label works as typed input on text and terminal surfaces alike:

- In play: `Buttons: [Pit 1] [Pit 2] [Pit 3] [Hint] [Reset] [Help]`
- Match over: `Buttons: [Next] [Reset] [Help]`

`Pit 1`–`Pit 3` sow that pool directly. The legacy keys still work: **A**/**D** move the cursor, **X** sows the cursor pool. Input is canonicalised before it can touch the move tape: case, surrounding brackets, extra spacing and `-`/`_` separators are ignored, and aliases (`1`, `pit1`, `pool 1`, `left`, `sow`, `tip`, `rematch`, `restart`, `?`, …) map to the same commands. Unknown input or extra words (`hint please`, `pit 1 extra`) are refused with a visible `! Not understood …` notice and use no turn — as do empty pits, cursor moves past an end, `Next` before the match ends, and sowing or hinting after it ends.

## Rules

Pick up an entire pool and drop one pebble into each successive pool, moving right along the bottom and left along the top. Include your bank, skip the CPU's bank, and keep going around if needed.

- End in your own bank to play again.
- End in a previously empty pool on your own side to capture the pebbles directly opposite plus the last pebble you dropped. If the opposite pool is empty, there is no capture.
- If either row empties, sweep the remaining pebbles into their own side's bank. This takes priority over an extra turn. The same sweep happens after 48 sows. Equal totals draw.

## Goal, danger, hints, score, levels

Every view shows a computed `GOAL:` line (current bank margin and what you need to lead) and a `DANGER:` line read off the board: a CPU sweep, capture or bank-last bonus loaded on this board, a nearly empty row of yours, the 48-sow sweep clock, or a bank deficit.

`Hint` simulates each pit plus the CPU reply and names the best pit with its reason (bonus turn, capture size, forced result), moving the cursor there. Hints are capped at 3 per match and cost 2 score points each; asking again on the same board repeats the paid hint for free, so there is nothing to farm.

Score is 10 per banked pebble, +25 for a win (+10 for a draw), +10 per CPU level above 1 on a win, minus 2 per hint, floored at zero. Final grades run S (105+) / A (85+) / B (65+) / C (45+) / D.

`Next` after a match starts a fresh board against a deeper CPU — level 1 is the original greedy one-ply reply, levels 2–5 look ahead 3, 4, 5 and 6 plies — capped at level 5, where `Next` is a max-level rematch. `Reset` replays at the level you have reached instead of dropping your setup. Every seed starts with the same distribution.

At level 1, sow pits **2, 3, 2, 2** (keys `x d x a x x`) to win 8–4. The greedy line `xdxaaxdxdx` loses 5–7 to a CPU capture.

## Saves

Version `P1` saves in `game/Game.roc` are even-length ASCII strings from 4 to 100 UTF-8 bytes storing the current column and up to 48 sowing choices for both sides. That legacy format is emitted byte for byte whenever the level and hint count are at their defaults, and old saves restore unchanged. Non-default setup adds an additive `X` suffix (two digits each: CPU level, hints used, move count of the last paid hint, `99` for none), e.g. a fresh level-2 match is `P101X020099`. The transient notice line is not saved. Malformed, non-canonical, inconsistent-suffix, or CPU-to-move transcripts fall back to `init(0)`; replaying the transcript validates every move against the turns before it.

## Platforms and capabilities

Declared in [`app.toml`](app.toml):

- App: `id = "pebble-sow"`, `name = "Pebble Sow"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program] kind = "roc-world"` (`source = "program/"`)
- Route: `/pebble-sow` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms (8): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/pebble-sow-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`game/Game.roc:505` returns `wants = |_m| "{}"`)

### Manifest (`app.toml`) Audit

| Field                                     | Declared in `app.toml`                                                                                                | Source & Contract Verification                                                                                                                                              |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `app.id` / `name` / `version`             | `pebble-sow` / `Pebble Sow` / `0.1.0`                                                                                 | Matches `app_id` in `records()` ([`game/Game.roc`](game/Game.roc) `L511`; `61` inline `expect` checks)                                                                      |
| `app.primary_genre` / `genres`            | `board` / `["board", "strategy"]`                                                                                     | Matches board catalog metadata in [`app.toml`](app.toml) (`app.toml:6-7`)                                                                                                   |
| `program.kind` / `source`                 | `roc-world` / `program/`                                                                                              | [`program/main.roc`](program/main.roc) (`L10`) exposes `Game.program` (`game/Game.roc:27-37`)                                                                               |
| `interfaces.web`                          | `mode = "adapter"`, `route = "/pebble-sow"`                                                                           | [`web/main.roc`](web/main.roc) (`L10`) exposes `Game.program`; builds `web/pebble-sow-web.wasm`                                                                             |
| `platforms.supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | [`stdio/main.roc`](stdio/main.roc) (`L20`) wraps `Inspect.stdio(Game.program)`; build wrappers delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh) |
| `platforms.default_surface` / `line_mode` | `text` / `true`                                                                                                       | Text-first line-oriented command interface in `game/Game.roc`                                                                                                               |
| `platforms.purity` / `permissions`        | `pure` / `[]` (`app.toml:22-23`)                                                                                      | Matches `wants = \|_m\| "{}"` in [`game/Game.roc`](game/Game.roc) (`L504-505`)                                                                                              |

## Tests and builds

From the repository root (remote CI is the supported verification path; `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/pebble-sow/game/main.roc  # 61 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pebble-sow/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pebble-sow/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pebble-sow/stdio/build.sh
```

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** `game/Game.roc` exports `Game.program` (`game/Game.roc:27-37`) with `wants = |_m| "{}"` (`game/Game.roc:504-505`), matching `app.toml:22-23` (`purity = "pure"`, `permissions = []`) under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (61 inline `expect` checks in `game/Game.roc`).
- **Host adapters:** `program/main.roc` binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`, [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md), `plaza_*` v1); `web/main.roc` binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), `web_*` v1, bundle `web/pebble-sow-web.wasm`); `stdio/main.roc` binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Inspect.stdio(Game.program)` via `id-midway-kit`, [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), `roc_init`/`roc_update`/`roc_view`, driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/pebble-sow"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) serve the same deterministic `text` surface (`line_mode = true`).

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "pebble-sow"`, `name = "Pebble Sow"`, `version = "0.1.0"`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/pebble-sow-web.wasm"`, `purity = "pure"`, `permissions = []`), `game/Game.roc` (`program` at `game/Game.roc:27-37`, `layout` at `L501-502`, `wants = |_m| "{}"` at `L504-505`, `records` at `L507-508`, `snapshot` at `L522-523`, `restore` at `L539-540`, and 61 inline `expect` checks), and `program/` / `web/` / `stdio/` midway build wrappers (`pkgs/id/scripts/build-midway.sh`).
- **Census & scheduled CI:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
