# Pyramid Sun

GOAL: clear all ten pyramid cards by daylight 12. A card is open when both cards directly below it have gone. The bottom row starts open. Work up to the king at the summit. Clearing the last card on the last daylight still wins; reaching daylight 12 with cards left loses at dusk, and a board with no open pair, king, or sun match left loses stranded on the spot.

Use `a`/`d` or `Left`/`Right` to move through the rows in reading order. Press `x` (`Pin`) to pin a card, then `x` (`Pair`) on another open card to remove a pair totalling 13. The ace is 1, jack 11, queen 12. The king clears alone (`King`). Pressing `x` again on a pinned card cancels the pin (`Unpin`). A failed pair, a covered or empty card, and every other rejected command costs nothing and explains itself on the `Notice:` line. In text mode `>` is the cursor, `+` the pin and `!` both.

The first card on the sun wheel can also make a pair. Use `z` (`Sun`) to combine it with the card under the cursor. Press `w` (`Rotate`) to advance time and rotate the wheel; rotating an empty wheel is rejected for free. Removing a pair, clearing a king, turning the wheel, or taking a hint costs one daylight and releases any pin. A cleared card earns ten points, with five more per daylight under par on victory. The view shows a grade pace line (S for a clean win three or more daylight under par, A under par, B at par, C/D slower wins, D near-miss loss, F loss) and the final grade at the ending.

There are 64 deals in four tiers of 16. Later tiers tighten par (12, 11, 10, 9) and cut the hint/undo allowance (3, 2, 2, 1). A `Hint` moves the cursor to a playable card and says why, but costs one daylight and 5 score, is capped per deal, and never spends the last daylight; it is free when the cursor already sits on the hinted card, even at the cap or on the last daylight. `Undo` replays the journal without its last entry, is capped per deal, and costs 10 score each. Spending sun cards on the wrong matches can strand the pyramid. `Reset` retries the same deal; `Next` deals the next puzzle after a win, dusk, or stranded end. Wrapping after deal 64 starts a new lap with one less daylight (floor 10) and one fewer hint/undo assist (floor 1), so the campaign keeps tightening. The view shows a `DANGER` line at 2 and 1 daylight left, and when only one playable card remains.

Version S2 saves the deal, cursor, pin and up to twelve paid actions in at most 41 bytes; additive `!N` (undos used) and `~L` (lap) suffixes appear only when nonzero, so restoring cannot farm more undos or shed a lap. Legacy S2 saves without suffixes restore as before. Replay must reproduce the save exactly, so illegal journal entries are rejected with a notice and a fresh deal.

## Platforms and build

`app.toml` (`id = "pyramid-sun"`, `name = "Pyramid Sun"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/pyramid-sun"`) declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/pyramid-sun-web.wasm"` (`game/Game.roc:460` returns `wants = |_m| "{}"` and `game/Game.roc` includes `27` inline `expect` tests). All three `build.sh` scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) delegate to `pkgs/id/scripts/build-midway.sh`.

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/pyramid-sun/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pyramid-sun/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pyramid-sun/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pyramid-sun/stdio/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/pyramid-sun/web/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/pyramid-sun/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pyramid-sun/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pyramid-sun/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/pyramid-sun/stdio/build.sh
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app pyramid-sun
```

## Host ABI & Platform Contracts

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), and the living host specifications:

- **Core entrypoint & wants:** [`game/Game.roc`](game/Game.roc) exports the 8-field `Game.program` record (lines 10–20: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) with `wants = |_m| "{}"` (line 460) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **World host ([`program/main.roc`](program/main.roc)):** binds `Game.program` against [`roc-world/platform.roc`](../../examples/roc-world/platform.roc) ([`roc-world/ABI.md`](../../examples/roc-world/ABI.md)); `program/build.sh` delegates to [`build-midway.sh`](../../scripts/build-midway.sh) to produce `program/pyramid-sun.wasm`.
- **Web WASM adapter ([`web/main.roc`](web/main.roc)):** binds `Game.program` against [`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) ([`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), `route = "/pyramid-sun"`, `mode = "adapter"`); `web/build.sh` delegates to [`build-midway.sh`](../../scripts/build-midway.sh) to produce `web/pyramid-sun-web.wasm`.
- **Stdio host ([`stdio/main.roc`](stdio/main.roc)):** wraps `Game.program` with `Inspect.stdio(Game.program)` via [`id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) against [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) ([`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)); `stdio/build.sh` delegates to [`build-midway.sh`](../../scripts/build-midway.sh) to produce `stdio/pyramid-sun-stdio`.

The view declares a state-aware `Buttons: [...]` row (for example
`Buttons: [Left] [Right] [Pin] [Rotate] [Hint] [Reset]` at the start,
`[Pair]`/`[King]`/`[Unpin]`/`[Sun]` when those apply (no dead `[Pin]` on an empty/covered slot or beside a non-pairing pin), and
`[Undo] [Next] [Reset]` after an ending). Every label works exactly as
typed in the text box or Quake terminal: commands are case-insensitive
and brackets are optional, so `[LEFT]`, `Left`, and `left` are the same.
Word aliases (`pin`, `pair`, `king`, `unpin`, `sun`, `rotate`, `hint`,
`undo`, `next`, `reset`, plus the tape keys `a`/`d`/`x`/`z`/`w`/`h`)
canonicalise to the tape keys, so journal replay is unchanged.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `pyramid-sun` Roc Plaza puzzle app (`pkgs/id/apps/pyramid-sun`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (patch-series handoff follows the [Patch-Series Exchange Contract (`r3`)](../../../../doc/living/patch-series-exchange.md#r3)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

## Manifest Drift & Census Verification

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) and platform entrypoints confirms zero manifest/source drift:

- **Identity & routing:** `id = "pyramid-sun"`, `name = "Pyramid Sun"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/pyramid-sun"`.
- **Platforms & purity:** `supported` lists all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/pyramid-sun-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source anchors:** `Game.program` (`game/Game.roc:10-20`), `records` (`452-453`), `layout` (`456-457`), `wants = |_m| "{}"` (`459-460`), `snapshot` (`469-470`), `restore` (`476-477`), and `27` inline `expect` checks.
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app pyramid-sun` alongside the `roc check` and `roc test` commands above.
