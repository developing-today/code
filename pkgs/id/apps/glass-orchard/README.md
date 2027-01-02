# Glass Orchard

Amber (A, the challenger) and Blue (B) share a five-by-five orchard. Each takes six turns to lay translucent glass over pairs of fruit. The number on each fruit is its value. Only the top color earns those points, so covering fruit steals it from whoever held it. The player with the higher total after turn 12 wins. Equal scores draw. Either player may instead concede mid-match and lose at once. The view states the GOAL and the DANGER (a cover steals both fruits; a rack flips only when used; edge panes are rejected; hint/retry raise the grade bar; concede loses at once, grade F) on every turn.

By default the host seed picks one of 25 fruit layouts (`seed % 25`); layout 0 is the canonical board used in the examples below, and the other layouts permute the same fruit, so a memorised opening line only works on the layout it was memorised for. Each rematch also advances to the next layout.

## Play

The view ends with a state-aware `Buttons:` row whose entries are the exact accepted commands, for example `Buttons: left | right | up | down | pane-x | pane-z | hint | pair | cpu` before play, `Buttons: left | right | up | down | pane-x | pane-z | hint | concede` in a locked paired match, and `Buttons: next | reset` once the match is over. The default-controls deck, the text box and the Quake terminal all drive these same commands. Capitalised and upper-case spellings work too, as do the short aliases: WASD moves, `x`/`z` (or Enter/Space) place, `p` pairs, `h` hints, `resign` concedes, `n` is next and `r` is reset. The brackets in the grid mark the first fruit. Each rack shows the direction and cell number of the second fruit. A dash means the pane would cross the edge.

- **X** takes a pane from the first rack, alternating between right and diagonally down-right.
- **Z** takes a pane from the second rack, alternating between down and diagonally down-left.

The unused rack stays as it was. Covering your own fruit again can change your opponent's options without changing your score. Try **X** on the first turn and **Z** on the second without moving. Blue takes the corner and the fruit below it for three points. Amber keeps the two points to the right.

Every rejected input — junk or an unknown command (including `help`/`?`, which do not silently buy a hint), an edge pane or cursor move, acting out of turn, pairing or summoning the cpu after play starts, `next` before the match ends, `concede` before a pane is placed or after the match ends, a locked reset — is a loud `ERROR:` notice in the view saying why, and changes nothing: board, racks, cursor, score and counts all stay put. An edge pane does not flip its rack.

`hint` moves the cursor to the start of the best pane (the placement leaving the mover furthest ahead, ties broken by layout) and reveals that pane; the best pane is not shown before a hint is pressed. Each hint raises the grade bar by two points of margin. At the end of the match it is graded S/A/B/C/D from the winning margin less the grade bar (two points per hint, two per replay of the round, two per round past the first); a draw is D and a concede is F however the score stood.

## Share a match

Share the controls for hotseat play — in hotseat anyone can move, reset, or concede for the side to move, and the view says so. To claim separate seats in a shared world, press `pair` before play as Amber and `pair` from another participant as Blue. Only the active seat can steer or place, but either seat may `concede` at any point mid-match, even off-turn, so nobody is trapped in a locked paired game. The host supplies positive, stable participant IDs (the cpu seat's reserved ID cannot claim a seat). A disconnected player needs the same ID to resume. While waiting for Blue, Amber may steer and hint but not place, may press `cpu` to face the cpu instead, or `reset` to cancel the pairing and return to hotseat; nobody else can summon the cpu or reset for them. `cpu` before play (from hotseat or a waiting lobby) makes the cpu Blue; only Amber can play, concede or reset that match, including mid-match.

Send `reset` to replay the current round with the same seats and layout; before any move, `reset` instead clears the setup back to hotseat. Replaying keeps any hints used and adds a retry to the grade bar, and clearing the setup keeps the hint/retry penalty too, so neither a hinted opening nor a losing attempt can be laundered into a clean grade by resetting. In paired play only a seat can reset, and only before play or after the match ends — a mid-match paired reset is rejected with an ERROR pointing at `concede`. After the harvest or a concede, `next` starts a rematch with the same seats on the next fruit layout: an A win escalates the round (even rounds start both racks slanted, and the grade bar rises), an A loss eases it back down (floor round 1), and a draw holds it. A stranger cannot reset, concede or start the rematch in a paired or cpu match.

Hosts queuing moves can send one event containing the turn (1 to 12), rack (`x` or `z`, either case) and absolute cell (0 to 24, left to right from the top row). For example, `1x0` followed by `2z0` plays the opening above. Numbered moves ignore cursor drift and reject stale or future turns, including a retry after control returns to the same seat, with an ERROR naming the required form. Use plain keys for live input only. Clear queued moves between matches because turn numbers restart.

A version 3 checkpoint holds both seat IDs, the cursor, up to twelve placements, the round, the hint count, the current notice, the layout seed, the retry count and the conceded side. Replay rebuilds the racks (including an even round's slanted start), visible layers and totals; only notices the game itself can set are accepted back, a hint notice only comes back paid for with the cursor where the hint left it (otherwise it would be a free oracle), and a concede only comes back mid-match from a side that could really concede (the cpu never concedes). Version 2 checkpoints (no seed/retries/conceded) and version 1 checkpoints (seat IDs, cursor and placements only) still restore, as layout 0 with no retries and no concede, version 1 also as round 1 with no hints and no notice. On a fresh layout-0 board, play `xzdxzsxzdxzsxzdxz` one key at a time for a Blue win, 18 to 2 (grade S). For an Amber win, send the numbered moves `1z7 2x0 3z8 4x0 5z3 6x5 7z18 8x5 9z16 10x10 11z13 12x10` for 23 to 17 (grade A, or B if a hint was used first).

## Local replay

Start the game with the unsigned seed `18446744073709551615` (`18446744073709551615n` in JavaScript) for the seed-zero opening driven by participant commands. This preset requests no subscriptions and ignores host events. The game keeps this preset across resets, rematches and save restores. Seed zero itself retains the ordinary subscriptions.

Try `x` then `z` to open on the canonical fruit layout. Rematches advance the layout normally. Only local saves include `"local_only":1`.

## Platforms & Capabilities

`app.toml` declares the runtime contract for `glass-orchard` (`id = "glass-orchard"`, `name = "Glass Orchard"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/glass-orchard"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/glass-orchard-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["players"]` (`app.toml:22-23`)
- The default `wants` response (`game/Game.roc:472-478`, wired into `Game.program` at `game/Game.roc:27-37`) subscribes to `["players"]` (or `[]` when `local_only` is active). 41 inline `expect` tests in `game/Game.roc` cover ordinary play and local replay.

From the repository root, run the inline `expect` suite and build each platform target via:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/glass-orchard/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/glass-orchard/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/glass-orchard/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/glass-orchard/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via `id-midway-kit`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants and capability parity** — `app.toml:22-23` declares `purity = "impure"` and `permissions = ["players"]`, matching `game/Game.roc:472-478` (`wants = |m| ...`, wired into `Game.program` at `game/Game.roc:27-37`, subscribing to `["players"]` by default and `[]` in `local_only` replay) per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
