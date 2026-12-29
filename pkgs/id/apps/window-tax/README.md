# Window Tax

The assessor taxes every window on the facade, so some rooms must be shuttered. Shutter exactly the right rooms.

- The number beside each row and under each column says how many rooms it shutters.
- No two shuttered rooms share a wall. Corners may touch.
- Tenants, shown in brackets, live in rooms that stay open. A tenant's number says how many of its four diagonals reach the edge of the facade without crossing a shutter. Every tenant keeps at least one.

W, A, S and D (or the arrow keys) move the cursor. X shutters or opens a room, and Z puts or clears a dot to note that a room stays open. The view declares a state-aware `Buttons:` row whose bracketed labels are exact lowercase commands (`[down] [right] [shutter] [dot] [hint] [level] [next]` on a fresh facade, `[reset] [next]` once a facade is closed): only commands that act in the current state are listed, so there are no wall-ward moves, no shuttering a tenant, and no spent hints. Typed words (`hint`, `next`, `reset`, ...), capitals and WASD are the same commands on text, terminal and button surfaces. Unknown input answers `ERROR` and changes no game state; a known command that cannot act here answers `NOTICE` and likewise changes nothing. A row or a column with too many shutters is marked with `!`, and so is a tenant left with fewer clear diagonals than its number. Two shutters that share a wall are called out at once. The view states the `GOAL` and warns `DANGER` with the presses left once par is spent.

V (level) cycles the level on this seed while a facade is in progress, but presses and hints already spent stay spent, so cycling away and back refunds nothing. Reset clears the board without refunding presses or hints, so a revealed answer cannot be replayed for a clean score; retrying after a loss eases the press count back to par, and replaying a won facade forfeits the unbanked win and starts at par at best. Next deals the next seed at any point: after a win inside the press budget it banks the points and escalates a level (Tutorial to Normal to Hard), after a loss it eases a level and keeps the banked points, and a mid-facade skip keeps the level and banks nothing. Each rung banks only once, so cycling back down to an easier facade cannot farm the bank; Hard, the top rung, banks on every win. H (hint) costs three presses, is capped at three a facade however often it is reset, and first opens a wrongly shuttered room, otherwise shutters one true room. The Tutorial is one fixed 5 by 5 facade with five shutters and three tenants, and it has exactly one solution. Normal is 6 by 6 with eight shutters, and Hard is 7 by 7 with eleven. Those two are dealt from the seed, so different seeds deal different facades: the shutters go down first, then tenants move into random lit rooms one at a time until a solver finds exactly one solution.

A solve inside the budget scores 500, plus 25 for every shutter press under twice the shutter count (par), with a grade from S (a clean one-press-per-shutter solve) down to D, and F for a loss; live score is 25 per satisfied row or column, and the view shows the running total with the banked points. The assessor allows three times the shutter count in presses: spending past the budget without solving loses the facade (a winning press still counts). Saves hold the seed and level the session started on plus every accepted input, transitions included, at most 900, and restore replays the session, so banked points, hints and resets are re-derived from play that actually happened and a forged tape can only reach states real play reaches. Legacy single-facade tapes restore exactly as before, including tapes that toggled or hinted past the press budget and hint cap before they existed; finishing such a tape past the budget scores and banks nothing and does not escalate.

## Platforms and build

`app.toml` declares `id = "window-tax"`, `name = "Window Tax"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/window-tax` (`mode = "adapter"`), and all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/window-tax-web.wasm"`, `purity = "pure"`, `permissions = []`, `wants = |_m| "{}"`, and 48 inline `expect` tests in `game/Game.roc`.

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/window-tax/game/main.roc  # 48 inline expect checks in game/Game.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/window-tax && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/window-tax && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/window-tax && bash stdio/build.sh'
```

The state-aware `Buttons:` row lists only lowercase commands that act in the current state. Live score is 25 per satisfied row/column with a grade at the end; `h` helps at a cost of three presses, capped at three a facade; the press budget is three times the shutter count with a `DANGER` warning past par; reset refunds nothing, `next` banks and escalates after a win, eases after a loss, and keeps the banked points either way.

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program`; `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) wraps `Game.program` with `Inspect.stdio(Game.program)` from `id-midway-kit`.
- **Capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc:466-467` (`wants = |_m| "{}"`).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `window-tax` Roc Plaza puzzle app (`pkgs/id/apps/window-tax`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
