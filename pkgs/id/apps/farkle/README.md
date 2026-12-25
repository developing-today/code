# Roc Farkle world

A two-player Farkle world program for `id`, sharing the platform in
`../../examples/roc-world`. Farkle is a traditional dice game played with six
dice; the first player to bank 10,000 points wins. On a turn the player rolls,
sets aside at least one scoring combination, then either rolls the dice that
are left or banks the points gathered this turn. A roll with nothing that
scores is a farkle: the turn's points are lost and play passes on. Setting
aside all six dice ("hot dice") lets the next roll use all six again.

Scoring: a single 1 is 100 and a single 5 is 50; three of a kind is the face
times 100 (three 1s are 1,000), and each die past three doubles it; a 1-6
straight or three pairs among six dice is 1,500. Every die set aside has to
score.

Inputs are `roll`, `bank`, `k` followed by the positions of the dice to set
aside (`k15` keeps the first and fifth dice shown), and `reset`.
Click-classified primary pointer `release`s work too: on a die in row 0 (four
columns per die) to select or deselect it (selected dice show bracketed, with
the selection's score previewed as `keep_score=`), then on `[keep]` in row 1
to set the whole selection aside — so combinations like three of a kind, a
straight, or three pairs are reachable by click, not only by typing `k`. The
typed equivalents are `t<position>` to toggle a die and `confirm` to keep the
selection. `[roll]` and `[bank]` are also in row 1.

It is the starter library's Farkle witness for seeded randomness with a
choice (#21553): the dice come from a xorshift generator seeded by the host
and kept in the state, so a replayed journal or a restored snapshot rolls
exactly the same dice on every peer.

Records are published as JSON: the dice in play, whose turn it is, the phase,
the turn's points, both scores, the winner, and an `app_result` block of kind
`match`. A snapshot is fixed width: the side to move, the phase, the dice left
and shown, the turn's points, both scores, who last farkled, then the
generator state and the seed. One that play could not leave (dice shown
before a roll, points off the 50-point steps, or a winner short of 10,000)
restores a new game.

## Build and test

`app.toml` registers `farkle` (`primary_genre = "dice"`,
`genres = ["dice", "push-your-luck"]`) on `/farkle` (`mode = "adapter"`) and
declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and
`permissions = []` (web bundle: `web/farkle-web.wasm`).

```sh
# Unit tests (from pkgs/id/apps/farkle/: 47 expects in game/Game.roc + 5 in stdio/main.roc)
roc test game/main.roc
roc test stdio/main.roc

# roc-world host
bash program/build.sh

# roc-web-wasm and roc-stdio hosts (from pkgs/id/apps/farkle/)
bash web/build.sh
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.
