# Poker Dice

Four seats each play eight hands. A hand starts with a roll of five
dice. Hold any dice and re-roll the rest, at most twice, then stand.
The dice are scored as a poker hand, and the highest total after eight
rounds wins. Tied leaders draw.

**Goal:** finish with the highest total. **Danger:** the CPU table
sharpens in the run-in (round 5 on), the final round scores double so
no lead is safe, and Hint/Auto assists are limited to three per match.
The view warns when a seat can no longer catch the leader, and the
finished match is graded S/A/B/C/D on the winning total.

| Hand            | Points | Example   |
| --------------- | ------ | --------- |
| Five of a Kind  | 20     | 4 4 4 4 4 |
| Four of a Kind  | 14     | 2 2 2 2 6 |
| Full House      | 10     | 3 3 3 5 5 |
| Straight        | 8      | 1 2 3 4 5 |
| Three of a Kind | 6      | 6 6 6 1 3 |
| Two Pair        | 4      | 5 5 2 2 1 |
| One Pair        | 2      | 6 6 1 2 3 |
| Bust            | 0      | 1 2 3 4 6 |

Points double in the final round. A straight is 1 to 5 or 2 to 6.
The hand is dice pips, not cards, so there are no suits and no
tiebreaks within a hand.

## Controls

The view ends with a state-aware `Buttons: [...]` row. Every label
works verbatim as a command (for example `Advance CPU` and
`Next match`), so button decks, the text box and a terminal all drive
the same game, and the whole core loop is playable by buttons alone.
Buttons that could only warn in the current phase — Roll with all
dice held or no re-rolls left, Hint/Auto once the assists are spent —
are not offered.

| Key / word                        | Action                                                                 |
| --------------------------------- | ---------------------------------------------------------------------- |
| `x` / `roll` / `throw` / `reroll` | Roll all five dice, then re-roll the unheld dice                       |
| `a` / `left`, `d` / `right`       | Pick the previous / next die                                           |
| `z` / `hold`                      | Hold or release the picked die                                         |
| `1`–`5`                           | Hold or release that die directly                                      |
| `f` / `stand` / `pass` / `bank`   | Stand and score the hand                                               |
| `hint` / `tip`                    | Spend an assist: hold the suggested dice (or be told to stand)         |
| `b` / `auto`                      | Spend an assist: play one decision for the current human               |
| `advance` / `Advance CPU`         | Play every CPU seat in a row                                           |
| `c` / `step`                      | Play one decision for a CPU seat                                       |
| `u` / `humans`                    | Before the first roll, cycle 1–4 human seats (default 1)               |
| `v` / `level`                     | Before the first roll, cycle the CPU level (default Normal)            |
| `next` / `Next match`             | After the match, same table, fresh dice                                |
| `rematch`                         | After the match, fresh dice with the CPU level raised (capped at Hard) |
| `reset` / `restart`               | Abandon the match: same table, fresh dice                              |

Capitalised button labels and single keys (`X`, `F`, …) work too.
A known command in the wrong phase, and any unknown typed command,
warns in the notice line and changes nothing else; host ticks stay
silent. Every roll and stand reports the hand, its points and the
running total or re-rolls left.

The view shows the standings, a leader line, and a goal line: the
score to catch, the points needed, the best total still reachable,
and a DANGER warning when catching the leader is impossible or only
a perfect run can tie. The finished match banners the winner (or
draw), a you-win / CPU-takes-it suffix in a one-human game, and the
grade.

Seats after the humans are the computer table, at the level set
before the first roll; it plays sharper from round 5 on. In a
four-human hotseat game there is no CPU.

## Snapshots

The game is pure and deterministic: the same seed and commands give
the same game everywhere. Snapshots restore exactly, including the
assists left; snapshots from the previous format still restore, with
the assists spent. A malformed or forged snapshot that does not
correspond to reachable play falls back to a fresh game. The notice
line is not stored: after a restore it resets to the last roll or
stand report, while dice, holds, scores, turn and assists are
preserved.

## Manifest & Platforms

Declared in `app.toml` and `game/Game.roc`:

- **Identity & genres**: `id = "poker-dice"`, `name = "Poker Dice"`, `version = "0.1.0"`, `primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`
- **Program & web interface**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/poker-dice"`), `wasm_bundle = "web/poker-dice-web.wasm"`
- **Supported platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "text"`, `line_mode = true`)
- **Purity, permissions & wants**: `purity = "pure"`, `permissions = []`; `game/Game.roc` returns `wants = |_m| "{}"`
- **Entrypoints**: `program/main.roc` (`Game.program`), `web/main.roc` (`Game.program`), and `stdio/main.roc` (`midway.Inspect.stdio(Game.program)` via `id-midway-kit`), with `program/build.sh`, `stdio/build.sh`, and `web/build.sh`

## Host ABI & Platform Contracts

- **Plaza ABI v1 (`program/main.roc`, `roc-world`):** Targets [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`plaza_*`, v1: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) via [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = Game.program`.
- **Web Wasm ABI v1 (`web/main.roc`, `roc-web-wasm`):** Targets [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`web_*`, v1) via [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = Game.program`, producing `web/poker-dice-web.wasm` matching `app.toml` `wasm_bundle`.
- **Native stdio (`stdio/main.roc`, `roc-stdio`):** Targets the native `x64musl` 3-callback stdio platform in [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)) with `program = Inspect.stdio(Game.program)` via [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc).
- **Capability & checkpoint contract:** Pure guest (`purity = "pure"`, `permissions = []` in `app.toml`); `wants = |_m| "{}"` at `game/Game.roc:590` issues no subscriptions or capability requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), and `snapshot`/`restore` (`game/Game.roc:620`–`624`) encode `utf8-text-v1` checkpoints (accepting legacy `P1` saves).
- **Text-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "text"` and `line_mode = true`.

## Build and test

From `pkgs/id`, inside `nix develop` (41 inline `expect` checks cover
the rules, assists, button-only win/lose play and snapshot replay;
`wants` returns `{}`):

```sh
roc test apps/poker-dice/game/main.roc
bash apps/poker-dice/program/build.sh
bash apps/poker-dice/stdio/build.sh
bash apps/poker-dice/web/build.sh
```
