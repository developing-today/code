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
(`w>3`, `6>f`, `4>7`; `waste>foundation`, spaces and capitals also work),
`auto` to send every card that can go home, `hint` for the best next step
(-25 pts), `undo` to take back the last move (again redoes it), `next` for a
fresh shuffle, `restart`/`reset` to replay the same shuffle keeping your
deal number and win count, and `help`. Illegal or unknown inputs explain
themselves and change nothing. The view shows a live score (cards home and
revealed, minus pass/hint/undo penalties), home count, deal and wins, a
button row `[Draw] [Hint] [Undo] [Auto] [Help] [Next] [Restart]`, and a
feedback line; winning shows a grade banner, and a stuck deal says so. Click-classified primary pointer `release`s work too: `[draw]` in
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
stock, the waste and the seven columns as two-digit cards, followed by
`|hints|undos|deal|wins|undo-point|message`; a bare old-format snapshot
without that suffix still restores with fresh counters. It is the one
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

- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `route = "/patience"`, `wasm_bundle = "web/patience-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` with 37 inline `expect` tests in `game/Game.roc` and 6 in `stdio/main.roc`, 43 total)

Additional build and test targets from `pkgs/id/apps/patience/`:

```sh
roc test game/main.roc
roc test stdio/main.roc
bash web/build.sh
bash stdio/build.sh
```
