# Hex Tactics

A deterministic, pure integer radius-3 axial hex skirmish built on `HexRules.roc`. Play hotseat as Side A and Side B, or toggle the deterministic tactical AI bot for Side B.

## Rules

- Board: axial hexagon of radius 3 (`q, r, s = -q-r` in `-3..3`, 37 cells).
- Seeded terrain: `(0,0)` is the **shrine**; `(1,-1)` and `(-1,1)` alternate **hill** and **forest** by `seed % 2`.
- Squads (each side): `infantry` (4 HP, move 1, range 1, power 2), `archer` (3 HP, move 1, range 2, power 1), `rider` (3 HP, move 2, range 1, power 2).
- Terrain modifiers: **hill** grants `+1` attack range; **forest** reduces incoming damage by `1` (minimum `1`).
- Victory: eliminate the opposing squad **or** hold the central shrine for 3 consecutive rounds. At round 24, higher remaining HP wins (tie is a draw).

## Commands

- `move q1,r1 q2,r2` — move one of your units to a legal empty hex.
- `attack q1,r1 q2,r2` — attack an enemy unit in range.
- `end` (or `pass`) — end the current side's turn.
- `bot` (or `solo`) — toggle the deterministic tactical AI bot for Side B (evaluates lethal attacks, shrine capture, hill/forest positioning, and threat avoidance).
- `hint` — name the bot's best action for the side to act, without playing it.
- `auto` — let the bot play the current side's whole turn.
- `next` — after the match, start the next seed (bot setting kept).
- `reset` — start a fresh match with the current seed.

The view shows the goal, live score (10 per HP, 25 per living unit, 15 per shrine round), danger warnings (shrine about to fall, round cap near, a unit at 1 HP), and declared buttons `[End] [Hint] [Auto] [Bot] [Next] [Reset]` for the default-controls deck, text box and Quake terminal; the text commands above remain the way to move and attack specific units.

Saves use `HistorySave` (`id-midway-kit`) and `records` emits `match` `app_result`, `RunGraph` proposals, and `id.backup/v2` manifests (`id-graph`).

## Hosts and checks

Declared in `app.toml` (`id = "hex-tactics"`, `version = "0.1.0"`, `primary_genre = "tactics"`, `genres = ["tactics", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/hex-tactics"`): supports all eight platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/hex-tactics-web.wasm"`, `purity = "pure"`, and `permissions = []`. In `game/Game.roc`, `wants = |_m| "{}"` (no runtime capability subscriptions or requests); `roc test game/main.roc` exercises 30 `expect` checks (14 in `game/Game.roc` and 16 in `game/HexRules.roc`).

From `pkgs/id/apps/hex-tactics`:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
