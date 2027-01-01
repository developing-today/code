# Bridge Builder

Brace a deck across a gap, then send the truck over. The gap is a lattice of joints three rows high. The cliffs on both sides and a seeded rock spire on the top row are anchors (`#`), and the deck along the bottom row is already laid. The view states the goal, the budget, what a crossing would score, and its provisional grade. The `Buttons:` row lists the exact typed commands for the current state (`[Undo]` appears once there is a build input to undo, `[Level]` only before building locks it, and the build controls disappear while the truck rolls or after a result); every label works verbatim in the text box and terminal.

WASD or the arrow buttons (`[left][up][down][right]`) move the cursor (`@`) between joints. H, U, R and L (or `[member-right]`, `[member-up]`, `[member-up-right]`, `[member-up-left]`) add a member from the cursor to the joint to the right, above, up and to the right, or up and to the left; pressing the key again turns a beam into a cable, and a third press removes it. A beam (`===`, `|`, `/`, `\`) costs 3 and holds 24. A cable (`---`, `:`) costs 2 and holds 16, but it can only hang a joint from a higher one. A deck segment holds 14. You cannot join two anchors or change the deck; a refused move or member says why with a loud `ERROR:` note (edge of the lattice, fixed deck, over budget, unknown command, …) and changes nothing else; hints and successes report as `NOTICE:`.

While building, a forecast solves the load with the truck on every segment. If any member would peak over what it holds, the view shows a `DANGER:` line counting them and naming the weakest with its peak load. `[Hint]`/`hint` explains what to strengthen (or, on an empty gap, how to hang the deck from the cliffs and the spire anchor, and on a sound bridge that the forecast is clear). Launching into a forecast collapse repeats the DANGER warning; launching clear says so.

X or `[send]` sends the truck. From then on the load settles every beat, one beat every 250 ms (in the terminal, enter `tick` for one beat). Every member weighs 2, shared by its two ends, and the truck adds its weight where it stands. Each joint is held up by the members that lead one step closer to an anchor, and it passes its load down those members in equal shares, the farthest joints first. A member carrying more than it holds breaks (`x`), and the load settles again, up to three rounds a beat, so one failure can bring down the next. A member over three quarters of its limit shows `!`. The truck (`T`) drives one segment every other beat; if its segment is gone or its joint is no longer held up, it falls. Building is locked while the truck rolls.

V or `[Level]` before building picks the level (moving the cursor or asking for a hint does not lock it; placing a member does): Easy is 6 segments with a budget of 30 and a 10-weight truck, Normal 8 segments with 45 and a 12-weight truck, and Hard 10 segments with 60 and a 14-weight truck. Hard is winnable well inside budget — a regression expect crosses seed 0 spending 45 of 60 with nothing broken (an earlier solver's "no Hard win" was a search limit, not the balance).

A crossing scores 1000 plus 10 for every unit of budget left and grades S/A/B/C/D for keeping at least 40/30/20/10/0% of the budget (the view shows the provisional grade while building); a fall scores 50 per segment and grades E past halfway, else F. After a result, `[Next]`/`next` deals a new gap — one level harder after a win (capped at Hard), the same level after a fall. `[Reset]`/`reset` (also `retry`/`repair`) while building clears the gap; after a launch — rolling, won or lost — it returns to building with the design kept and broken members whole again, so a collapse is repaired rather than rebuilt and a win can be retried for a better score. `[Undo]`/`undo` removes the last build input. Saves hold the seed, the level and every accepted build/move/launch/beat input, at most 900, and restore replays them; the transient hint/feedback note is not saved.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/bridge-builder/app.toml` and `game/Game.roc`:

- **App metadata:** `id = "bridge-builder"`, `name = "Bridge Builder"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"` / `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/bridge-builder"`
- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bridge-builder-web.wasm"`)
- **Source & WANTS contract:** `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc` (44 inline `expect` checks) defines `wants` at `game/Game.roc:460` via `RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)` (250 ms beat while the truck is running and `in_progress`), conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/bridge-builder-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): binds `Inspect.stdio(Game.program)` via `id-midway-kit`
- **Build scripts:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` each delegate to `pkgs/id/scripts/build-midway.sh`.

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 44 inline `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/bridge-builder/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/bridge-builder/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bridge-builder/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/bridge-builder/stdio/build.sh
```

Buttons/words (`[send]`, `[Hint]`, `[Next]`, `[Reset]`, `[Undo]`, `[Level]`, `[member-up]`, arrows) canonicalise to the same actions as the keys, for the button deck, the text box and the terminal alike. The snapshot format (`BB1` seed/level/tape) is unchanged, so legacy saves restore as before.

## Manifest Drift Audit

- **Audited at:** `c93c01a5aef881bd9474e5d4afe0749a95900b07` (`2027-01-01T14:21:44Z` / `2027-01-01T08:21:44-06:00`, model `Gemini`)
- **Manifest check:** `app.toml` matches `game/Game.roc` (`wants` at lines 459–460 calling `RocCap.beat_subscription(m.running and m.phase == "in_progress", 250)`, `purity = "impure"`, `permissions = ["time.tick"]`), `program/main.roc`, `web/main.roc`, and `stdio/main.roc`.
- **Tests verified statically:** 44 inline `expect` checks in `game/Game.roc` (0 code/manifest drift).
