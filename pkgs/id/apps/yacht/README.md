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

Each level has a target score: 150 at level 1, rising by 25 a level to a
250 cap. The view shows a `GOAL:` line (level, target, points still needed
and the pace per open category, banked score) and a `DANGER:` line (slack
against the best reachable total, no rerolls left, the upper bonus out of
reach, or the target itself out of reach). Finishing at or above the target
is a win and is graded S/A; below it is a loss, graded B/C/D by how close it
came. `next` then banks a winning score and raises the level and target, or
retries the level after a loss with the bank untouched; either way the new
game continues the generator, so its dice differ. `reset` replays the same
seed keeping level, bank and hints already spent.

Inputs are `roll`/`r`, a die number `1`-`5` or `hold 1`-`hold 5` to hold or
release it after a roll, a category name (`ones` ... `sixes`,
`three kind`, `four kind`, `full house`, `small straight`,
`large straight`, `yacht`/`yahtzee`, `chance`, optionally
`score <category>`; underscores and hyphens also work) to score there,
`hint`, `help`, `next`, and `reset`. Input is case-insensitive and
canonicalised before it is recorded, bracketed button labels work verbatim,
and unknown or extra words are refused with a visible notice that uses no
roll or turn; a known move that is not available now (a fourth roll, a hold
before rolling, a used category, `next` mid-game) is refused the same way.
`hint` gives hold/score advice from the current dice, capped at three per
game. Open categories preview what they would pay now, `*` marking the best.
Click-classified primary pointer `release`s work too: on a die in row 0
(four columns per die) to hold it, anywhere on the roll line (row 1) to
roll, and on a category's row (rows 2-14) to score it.

The declared buttons are state-appropriate — only moves that work right now
are listed, and every label works as input:

- before rolling: `Buttons: [Roll] [Hint] [Reset] [Help]`
- between rolls: `Buttons: [Roll] [Hold 1] [Hold 2] [Hold 3] [Hold 4] [Hold 5] [Hint] [Reset] [Help]`, plus a second `Buttons:` row with one button per open category (e.g. `[Ones]` ... `[Chance]`)
- after the third roll: `Buttons: [Hint] [Reset] [Help]`, plus the open-category row
- game over: `Buttons: [Next] [Reset] [Help]`

It is the starter library's Yacht witness for seeded randomness (#21553): the
dice come from a xorshift generator seeded by the host and kept in the state,
so a replayed journal or a restored snapshot rolls exactly the same dice on
every peer.

Records are published as JSON: the dice, the rolls used this turn, a `scores`
object with `null` for unused categories, the total, level, target, bank,
hints spent, grade, a `result` of `win`/`lose`/`in_progress`, and an
`app_result` block of kind `score`. A snapshot is fixed width: rolls, dice,
holds, the thirteen scores, the generator state and the seed, then the setup
(level, bank, hints spent, notice code). The older snapshot form without the
setup suffix still restores, at level 1 with an empty bank. One that play
could not leave (dice before a roll, holds outside a turn, a score above its
category's maximum, a turn in progress after the last category, or a setup
past its caps) restores a new game.

## Build and test

Per `app.toml` (`id = "yacht"`, `name = "Yacht"`, `version = "0.1.0"`,
`primary_genre = "dice"`, `genres = ["dice", "push-your-luck"]`), this pure,
permission-free app (`purity = "pure"`, `permissions = []`,
`default_surface = "text"`, `line_mode = true`, web adapter route `/yacht`,
`wasm_bundle = "web/yacht-web.wasm"`) supports `roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
from the shared `game/Game.roc` package (84 in-source `expect` tests in
`game/Game.roc` plus 6 in `stdio/main.roc`, 90 total):

```sh
roc test game/main.roc        # 84 in-source expect tests in game/Game.roc
roc test stdio/main.roc       # 6 in-source expect tests in stdio/main.roc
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

## Host ABI & Platform Contracts

- **Canonical ABI specs:** [`roc-world` ABI](../../examples/roc-world/ABI.md) and [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md)
- **Manifest (`app.toml`):** `id = "yacht"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/yacht"`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/yacht-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Target bindings:** `program/main.roc` (`Game.program` on `roc-world`), `web/main.roc` (`Game.program` on `roc-web-wasm`), and `stdio/main.roc` (custom `roc-stdio` wrapper over `Game.State`)
- **Purity & host wants:** `purity = "pure"`, `permissions = []`; `game/Game.roc` declares `wants = |_model| "{}"` (no host capability requests or runtime ABI drift)
