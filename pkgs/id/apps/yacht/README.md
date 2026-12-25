# Roc Yacht world

A one-player Yacht world program for `id`, sharing the platform in
`../../examples/roc-world` alongside standalone `roc-web-wasm` and `roc-stdio`
adapters. Yacht is the public-domain dice game Yahtzee grew out of. Each turn
the player rolls five dice up to three times, holding any of them between
rolls, then scores the dice in one of thirteen categories: ones to sixes, three
and four of a kind, full house (25), small straight (30), large straight (40),
yacht (five of a kind, 50) and chance. Each category is used once, so a game is
thirteen turns, and 63 or more in the upper six earns a 35-point bonus. There
are no extra-yacht bonuses or joker rules.

Inputs are `roll`/`r`, a die number `1`-`5` or `hold 1`-`hold 5` to hold or release it after a roll,
a category name (`ones` ... `sixes`, `three_kind`/`three kind`, `four_kind`, `full_house`/`full house`,
`small_straight`, `large_straight`, `yacht`, `chance`, optionally `score <category>`) to score there, and
`reset`. Open categories preview what they would pay now, `*` marking the best. Click-classified primary pointer `release`s work too: on a die in row
0 (four columns per die) to hold it, anywhere on the roll line (row 1) to roll,
and on a category's row (rows 2-14) to score it.

It is the starter library's Yacht witness for seeded randomness (#21553): the
dice come from a xorshift generator seeded by the host and kept in the state,
so a replayed journal or a restored snapshot rolls exactly the same dice on
every peer.

Records are published as JSON: the dice, the rolls used this turn, a `scores`
object with `null` for unused categories, the total, and an `app_result` block
of kind `score`. A snapshot is fixed width: rolls, dice, holds, the thirteen
scores, then the generator state and the seed. One that play could not leave
(dice before a roll, holds outside a turn, a score above its category's
maximum, or a turn in progress after the last category) restores a new game.

## Build and test

Per `app.toml`, this pure, permission-free app (`purity = "pure"`,
`permissions = []`, `default_surface = "text"`, `line_mode = true`, web adapter
route `/yacht`, `wasm_bundle = "web/yacht-web.wasm"`) supports `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`,
and `roc-ssh` from the shared `game/Game.roc` package (which carries the 49
in-source `expect` tests):

```sh
roc test game/main.roc        # 49 in-source expect tests in game/Game.roc
bash program/build.sh         # builds program/yacht.wasm (roc-world)
bash web/build.sh             # builds web/yacht-web.wasm (roc-web-wasm)
bash stdio/build.sh           # builds stdio/yacht-stdio (roc-stdio)
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/yacht.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 726f6c6c  (roll)
```
