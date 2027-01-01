# Glimmer Otter

A turn-based tactical river-foraging puzzle-action game across three escalating river stages (**Mossy Creek**, **Whirlpool Bend**, and **Rapids Gorge**). Gather all three glimmer pearls (`*`) on each stage to unlock the den (`H`) while chaining shells (`s`) and berries (`b`) for combo multipliers, managing your seven-breath meter, diving under logs, bracing against currents and whirlpools, and hiding in kelp from patrolling predators.

## Controls

Every spelling below canonicalises to the same tape key, so WASD, arrows, plain words, and the state-aware `Buttons:` row (e.g. `Buttons: down right brace hint reset` at spawn; only commands that do something right now, spelled exactly as accepted, for the host's default-controls deck / text box / terminal) are interchangeable. Text input is preserved: type a word like `hint` or `reset` as a whole command. Unknown or inapplicable commands are a loud `ERROR:` with zero game change. The HUD shows a `GOAL:` line and any `DANGER:` warning.

- **W A S D**, **arrow keys** (`^` `<` `v` `>`), or **`up` / `down` / `left` / `right`** — walk on mossy banks or swim in water (one tile per stroke).
- **X** or **`brace`** — brace for your next stroke (resists current push and whirlpool spin at +1 extra breath; blocked moves keep the brace).
- **Z** or **`dive`** (also `surface`) — dive or surface in water (costs 2 breath per stroke while submerged; dodges the Heron `G`, slips under log jams `=`, and avoids whirlpool spin; auto-surfaces on dry ground). You cannot dive on dry ground or surface directly beneath a log jam.
- **H** or **`hint`** — hint: names the nearest uncollected pearl (or the den `H` once all pearls are gathered), its coordinates and distance, and the first heading toward it (`head right`, etc.). Costs 25 score (floored at 0), capped at 3 per stage — not a free oracle. Ties break by pearl list order, so the hint is deterministic.
- **U** or **`undo`** — take back the last effective action (stroke, brace, dive, hint, or next). Taped as `u` with an escalating cumulative score penalty (25·undos·(undos+1)/2 total, max 20 undos), so brute-force trial-and-error cannot farm a clean score/grade; redoing a pickup nets a loss. Works after a stage clear, a win, or a loss; nothing to undo is an `ERROR:`.
- **N** or **`next`** — the way out of a terminal state (a no-op mid-run). After **victory** it starts a new **lap**: score, best, and total steps carry over, lives refill, the seed increments (re-phasing predator patrols), and nightfall comes 4 steps sooner per lap (capped at 20). After a **loss** it **retries eased** (mercy, capped at 2: +1 life and nightfall 8 steps later per loss) from Stage 1 at the base seed with score reset and best kept. Win escalates, loss eases.
- **`reset`** — restart the run from Stage 1 at the base seed (lap 1) while keeping your **Best** score.

The HUD always shows lives, air, pearls, combo, score, best, par, steps left before nightfall, and lap. A persistent `DANGER:` line warns when air is low (≤2) in the water, when a predator you are exposed to is adjacent, or when its next patrol tile is the tile you are standing on (kelp and dry bank shelter from both predators; diving shelters only from the heron). After a win or loss the same line prompts for Next / Undo / Reset instead of leaving a dead end.

## Legend

| Glyph                       | Meaning                                                                                                               |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `O` / `@` / `D` / `C` / `X` | Otter: on bank / swimming / diving / hidden in kelp / defeated                                                        |
| `#`                         | Boulder wall (impassable)                                                                                             |
| `.`                         | Mossy bank (refills breath to 7/7, auto-surfaces, safe from predators)                                                |
| `~`                         | Calm water (1 breath/stroke on surface, 2 diving)                                                                     |
| `>` `<` `^` `v`             | Flowing river current (pushes 1 extra tile on entry unless braced)                                                    |
| `K`                         | Kelp bed (hides otter from **both** Heron `G` and Pike `P`)                                                           |
| `=`                         | Fallen log jam (blocks surface swimming; dive `Z` to slip underneath)                                                 |
| `%`                         | Whirlpool (unbraced surface spins 1 tile clockwise +2 breath; braced resists +1 breath; diving avoids spin +1 breath) |
| `G`                         | Great Blue Heron patrol (dodged by diving `Z`, kelp `K`, or dry bank `.`)                                             |
| `P`                         | River Pike patrol (strikes swimming **and** diving otters; dodged only by kelp `K` or dry bank `.`)                   |
| `*`                         | Glimmer pearl (200 base pts; collect all 3 to open den `H`)                                                           |
| `s`                         | River shell (100 base pts; builds combo chain)                                                                        |
| `b`                         | Wild berry (75 base pts, restores +2 breath up to 7/7)                                                                |
| `H`                         | River den / stage exit                                                                                                |

## Scoring, Combos & Stages

- **Combo chains:** Each pickup (`*`, `s`, `b`) increments your multiplier (up to **x5**) and refreshes a 7-step combo window. Switching item types mid-chain awards a **+50 diversity bonus**.
- **Lives:** Start with 3 hearts (`♥3/3`). Running out of air or getting caught by a predator costs 1 heart and respawns you at the stage's starting bank with full breath (breaking your combo). Losing all 3 hearts or hitting nightfall ends the run — then `next` retries, `undo` takes back the fatal stroke, or `reset` restarts.
- **Stage progression & Par bonus:**
  1. **Mossy Creek** — Par `28`, limit `72` steps (currents, kelp, heron, log jam).
  2. **Whirlpool Bend** — Par `34`, limit `88` steps (adds whirlpools and pike patrol).
  3. **Rapids Gorge** — Par `56`, limit `96` steps (NW den behind log jam, twin whirlpools, dual patrols).
- Clearing a stage awards `+100` plus remaining `air * 15` and a par bonus (`150 + (par - steps) * 10` when `steps <= par`). Clearing Stage 3 adds `lives * 100`. Winning is not a dead end: `next` starts a harder lap (seed +1, nightfall 4 steps sooner per lap up to 20) with your score carried over.
- **Grade:** Terminal runs grade **S–F** (HUD + records): S/A need a clean win (no mercy, few/no undos, lives kept, par-ish pace — 118 total par steps per lap), B/C for other wins, D/E/F for a loss by stage reached.
- **Seeds & saves:** The seed deterministically shifts predator patrol phases (12 phases, `seed % 12`). Snapshots use `GO3:<base_seed>:<start_best>:<tape>:<checksum>` (up to 20,000 bytes); the checksum covers seed/best/tape so hand-editing `start_best` no longer forges a save, and restore validates by full replay. The tape holds canonical keys only (`w`/`a`/`s`/`d`/`x`/`z`, plus `h` hint, `n` next, `u` undo, `!`/`e` error markers). Legacy `GO2:<seed>:<best>:<tape>` saves restore bit-exactly under the old rules (free hint, 4 patrol phases, un-eased retry) and re-snapshot as `GO2`; `reset` starts a fresh GO3 run. (Legacy GO2's best field remains unauthenticated — display-only, kept for compatibility.)

## Verified Seed-0 Playthrough (Par on All 3 Stages)

```text
Stage 1 (Mossy Creek, 24 steps):    dddswddaawwawaddddwdddzdd
Stage 2 (Whirlpool Bend, 29 steps): wwdddddssddsssdssdwwwawwdwzddd
Stage 3 (Rapids Gorge, 50 steps):   ssssddddwaaawwddddwddsdwddwwxsssaasxaawaawwaaxaadwzaaa
```

After the Stage 3 clear, `next` begins lap 2 at seed 1 with the victory score carried over.

## Platforms and verification

`app.toml` (`id = "glimmer-otter"`, `name = "Glimmer Otter"`, `version = "0.1.0"`, `primary_genre = "adventure"`, `genres = ["adventure", "puzzle"]`, `[program]` `kind = "roc-world"` with `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/glimmer-otter"`) declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/glimmer-otter-web.wasm"`, `purity = "pure"`, and `permissions = []` (`game/Game.roc` returns `wants = |_m| "{}"` and contains 115 `expect` checks).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/glimmer-otter/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/glimmer-otter/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/glimmer-otter/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/glimmer-otter/stdio/build.sh
```

## Host ABI & Platform Contracts

`glimmer-otter` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/glimmer-otter"`, `wasm_bundle = "web/glimmer-otter-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `Game.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for `wasm32` host execution (`program/glimmer-otter.wasm` via `program/build.sh` / `build-midway.sh`) and text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/glimmer-otter`.
- [**`roc-stdio`**](../../examples/roc-stdio/README.md) (`stdio/main.roc` -> `Inspect.stdio(Game.program)` via `id-midway-kit`): Builds the native `x64musl` CLI (`stdio/glimmer-otter-stdio` via `stdio/build.sh` / `build-midway.sh`) bridging the shared `Game.program` contract (`game/Game.roc:61`) to line-mode stdio inspection and CLI play.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`game/Game.roc:1198-1199`)**: `wants = |_m| "{}"` emits an empty capability request object on every state, conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/glimmer-otter/app.toml`, `game/Game.roc` (1728 lines, 115 inline `expect` tests), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` (audited at `origin/main` `1ed74ef81f81`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                           | Verified Source / Contract                                                                    | Status |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                    | `"glimmer-otter"`                                                                                                     | `game/Game.roc:1210` (`"app_id":"glimmer-otter"` in `records`, tested at `L1552`)             | Match  |
| `[app].name`                  | `"Glimmer Otter"`                                                                                                     | `README.md` title                                                                             | Match  |
| `[app].version`               | `"0.1.0"`                                                                                                             | Initial release manifest version                                                              | Match  |
| `[app].primary_genre`         | `"adventure"`                                                                                                         | Three-stage river-foraging puzzle-action adventure                                            | Match  |
| `[app].genres`                | `["adventure", "puzzle"]`                                                                                             | Turn-based tactical foraging, diving, and patrol avoidance                                    | Match  |
| `[program].kind`              | `"roc-world"`                                                                                                         | `program/main.roc:10` binds `Game.program` (`game/Game.roc:51-61`)                            | Match  |
| `[program].source`            | `"program/"`                                                                                                          | `program/main.roc` and `program/build.sh` present                                             | Match  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                           | `web/main.roc:10` binds `Game.program` to `roc-web-wasm`                                      | Match  |
| `[interfaces.web].route`      | `"/glimmer-otter"`                                                                                                    | Canonical adapter route matching `app.id`                                                     | Match  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`) | Match  |
| `[platforms].default_surface` | `"text"`                                                                                                              | Text river grid, HUD, and state-aware `Buttons:` row                                          | Match  |
| `[platforms].line_mode`       | `true`                                                                                                                | Line-command movement, brace, dive, hint, undo, and reset protocol                            | Match  |
| `[platforms].wasm_bundle`     | `"web/glimmer-otter-web.wasm"`                                                                                        | `web/build.sh:9` invokes `pkgs/id/scripts/build-midway.sh`                                    | Match  |
| `[platforms].purity`          | `"pure"`                                                                                                              | `wants` returns `"{}"` unconditionally (`game/Game.roc:1198-1199`)                            | Match  |
| `[platforms].permissions`     | `[]`                                                                                                                  | Zero host capabilities or subscriptions requested in `wants`                                  | Match  |
