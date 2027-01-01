# Canasta

Four-player partnership Canasta for Plaza on `roc-world`, `roc-web-wasm`, and
line-oriented `roc-stdio`. Team A is p1 and p3, team B is p2 and p4. The game is
dealt from a seeded double deck with four jokers and plays to 5000 points.

## Controls

Commands are for the seat whose turn it is.

- `draw` takes the top card of the stock.
- `pickup 7H 7S` takes the whole discard pile, melding its top card with the
  named cards from the hand. `pickup` alone adds the top card to the team's
  meld of that rank when the pile is not frozen.
- `meld 7H 7S 7C / 2C KH KD` lays down groups separated by slashes. A rank on
  its own, as in `meld 7 2C`, adds the cards to the team's meld of that rank.
- `discard 9C` ends the turn. Discarding or melding the last card goes out.
- `hint` suggests a phase-appropriate move (`Hint: ...`) and is recorded in
  `history` for snapshot replay.
- `next` deals the next hand once a hand is over.
- `as p1` to `as p4` shows that seat's hand and lets only that seat act;
  `as turn` follows the seat to move, and `as spectator` hides every hand.
- `new` starts the next game; `reset` returns to the seed's first game.

The view footer includes `[Draw] [Hint] [Next] [New] [Reset]` action buttons,
and illegal moves report `That move is not legal now. Type hint for a suggestion.`
Cards are a rank then a suit: `AC`, `7D`, `10H` or `TH`, `KS`, and `JK` for a
joker. Commands are not case sensitive. `stdio/main.roc` exposes
`Game.stdio_program` directly.

## Rules

- Eleven cards each, dealt from the dealer's left. Red threes are laid down by
  themselves and replaced, from the deal and from the stock, and score 100
  each, 800 for all four, or count against a team with no melds.
- A meld is three or more cards of one rank with at least two natural cards
  and at most three deuces or jokers. Black threes meld only when going out.
- A team's first meld must be worth 15, 50, 90 or 120 points, depending on its
  score (below 0, below 1500, below 3000, or more).
- The pile can be taken only when its top card is natural. A pile holding a
  wild card, or any pile for a team with no melds yet, is frozen and needs two
  natural matching cards from the hand.
- Seven or more cards make a canasta: 500 when natural, 300 when mixed. A
  player may go out only when the team has a canasta, and must keep at least
  two cards after melding otherwise. Going out scores 100.
- At the end of a hand, cards left in both partners' hands count against the
  team. The hand also ends when the stock runs out.

## State, Wants, Records, and Snapshots

- **`wants`**: `wants = |_model| "{}"` at `game/Game.roc:748-749` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"canasta"`), `seed`, `game`
  (string), `hand`, `dealer`, `turn`, `phase` (`"draw"`, `"play"`, `"over"`,
  `"done"`), `viewer`, `scores`, `red_threes`, `melds`, `hand_sizes`, `stock`,
  `pile_size`, `pile_top`, `frozen`, `last_hand`, `winner` (string or `null`),
  `message`, `hash` (string), `history_length`, and `app_result`
  (`app_id: "canasta"`, `result_kind: "score"`,
  `players: ["p1", "p2", "p3", "p4"]`,
  `outcome` in `"finished" | "in_progress"`, `summary`). No card held in a hand
  appears in `records`; the view shows one seat's hand at a time.
- **`snapshot` / `restore`**: Encodes JSON
  `{"version": 1, "seed": <u64>, "history": [<canonical commands>], "hash": "<u64>"}`.
  `restore` validates all four required keys and `version == 1`, replays
  `history` (requiring every step to change state), verifies
  `rebuilt.history == history` and the replay `hash`, and falls back to
  `init(0)` on any parse, validation, replay, or hash failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `canasta` (`name = "Canasta"`, `version = "0.1.0"`,
  `primary_genre = "card"`, `genres = ["card", "tabletop"]`,
  `[program] kind = "roc-world"`, `source = "program/"`,
  `[interfaces.web] mode = "adapter"`, `route = "/canasta"`,
  `wasm_bundle = "web/canasta-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`, `layout` delegates directly to `view`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at `game/Game.roc:748-749`).

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/canasta/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/canasta/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/canasta/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/canasta/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app canasta
nix develop ./pkgs/id --command bash pkgs/id/apps/canasta/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/canasta/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/canasta/program/build.sh
node pkgs/id/apps/canasta/test-web.mjs
```

- `roc test pkgs/id/apps/canasta/game/main.roc` runs the 14 inline `expect`
  tests in `game/Game.roc` (including `hint`, action buttons, and snapshot replay).
- `program/build.sh` produces `program/canasta.wasm` and `web/build.sh`
  produces `web/canasta-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`;
  `web/build.sh` also runs `wasm_size_budget`).
- `stdio/build.sh` produces `stdio/canasta-stdio` (`--target=x64musl`).
- `test-web.mjs` plays whole games to 5000 on five seeds with a simple test-only
  player, mixing in viewer switches and illegal input, and compares the browser
  build with an independent JavaScript port after every command, including a
  check that no hand leaks into the records.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:51-61`) targeting the Wasm32
  8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, bundle `web/canasta-web.wasm`) targeting the Web Wasm ABI v1
  (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program` at `game/Game.roc:62-67`) targeting the native `x64musl`
  3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:748-749` returns `"{}"` (no live host
  subscriptions or requests), matching `purity = "pure"` and `permissions = []`
  in [`app.toml`](app.toml) (`app.toml:22-23`) under the host capability contract in
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)
  (14 inline `expect` checks in `game/Game.roc`).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (925 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`), and [`test-web.mjs`](test-web.mjs) at base commit `53be748209f8` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "canasta"`, `name = "Canasta"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/canasta"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, and `wasm_bundle = "web/canasta-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`game/Game.roc:748-749`), with `Game.program` (`61`), `Game.stdio_program` (`67`), `layout` (`745-746`), `records` (`776-803`, emitting `"app_id": "canasta"`), `snapshot` (`815`), `restore` (`818`), and `14` inline `expect` checks (`840-921`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app canasta` alongside `roc test pkgs/id/apps/canasta/game/main.roc` and `node pkgs/id/apps/canasta/test-web.mjs`.
