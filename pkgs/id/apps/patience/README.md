# Roc Patience world

A one-player patience world program for `id`, sharing the platform in
`../../examples/roc-world`. It plays Klondike-style solitaire: fifty-two cards
are shuffled from the host's seed, seven columns get one to seven cards with
only the last of each face up, and the other twenty-four start in the stock.
A draw turns the top stock card onto the waste, one at a time, and once the
stock is empty the next draw turns the waste back over, as often as the player
likes. A column takes a card one rank lower and of the other colour, an empty
column takes only a king, and a run of face-up cards moves together from the
first card that fits. Each foundation builds one suit up from the ace, and a
column turns up its next card when the last face-up one leaves. The game is
won once all fifty-two cards are home.

Inputs are `draw` (or `d`), a move written as `from>to` where `from` is `w`
(the waste) or a column `1`-`7` and `to` is `f` (the foundations) or a column
(`w>3`, `6>f`, `4>7`), `auto` to send every card that can go home, and
`reset`. Click-classified primary pointer `release`s work too: `[draw]` in
row 0, the waste in row 0 (columns 16-23), the foundations in row 1, and the
tableau from row 2 down, four columns a pile. A first click picks a pile, a
click on another pile moves the picked card or run there, and a second click
on the picked pile sends its card home.

It is the suite's hidden-information witness for a single viewer (#21455):
face-down cards and the stock's order never appear in the view or the
records, only as counts. The view shows each face-down card as `##`, and the
records give each column's face-down count and face-up cards.

Records are published as JSON: the stock count, the waste's top card, the
foundations by suit, each column's face-down count and face-up cards, the
moves and passes, the picked pile, whether the game is won, and an
`app_result` block of kind `solo`. A snapshot is the seed, the moves, the
passes, the picked pile, the foundations and the face-down counts, then the
stock, the waste and the seven columns as two-digit cards. It is the one
place that holds the face-down cards, so a game can be checkpointed and
resumed. One that play could not leave (a card missing or twice, a
foundation past the king, more face-down cards than a column was dealt, a
face-up run out of order, or a pick of an empty pile) restores a new game.

## Build and test

```sh
cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

### Declared Manifest (`app.toml`)

- **App & Program:** `id = "patience"`, `name = "Patience"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`
- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `[interfaces.web] mode = "adapter"`, `route = "/patience"`, `wasm_bundle = "web/patience-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` with 39 inline `expect` tests in `game/Game.roc` and 6 in `stdio/main.roc`, 45 total)

Additional build and test targets from the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/patience/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/patience/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/patience/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/patience/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/patience/stdio/build.sh
```

Arcade pass: live score/grade where missing, `hint` (score cost, names or
picks a legal move), `undo` of the last move where missing, `next` after a
win, and a declared button row for the default-controls deck / text box /
Quake terminal. Keyboard/text input preserved.

## Host ABI & Platform Contracts

- **Canonical ABI & capability specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (Plaza `roc-world` host ABI), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), [roc-stdio/README.md](../../examples/roc-stdio/README.md) (`roc-stdio` line-protocol host), and [id-caps/WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) (`wants` capability protocol).
- **Platform bindings**:
  - `program/main.roc` — binds `Game.program` (`game/Game.roc:64`) to the `roc-world` platform.
  - `web/main.roc` — binds `Game.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/patience-web.wasm"`).
  - `stdio/main.roc` — binds a line-oriented wrapper delegating to `Game.program` (with `midway.Inspect` and `lib.RocText`) to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`game/Game.roc:464-465`) returns `"{}"` unconditionally (`wants = |_model| "{}"`), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.
