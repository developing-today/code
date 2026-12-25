# Anagram Arena

A deterministic single-player anagram round for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Each deal shows a seeded,
shuffled rack of seven letters. Build words of three or more letters from the
rack, using each letter no more often than the rack holds it. The word list for
each rack is bundled in `game/Game.roc`, so play is offline and deterministic.

## Rules and controls

- Type a word, or `guess WORD` (also `play`/`submit`/`try WORD`), in either
  case; trailing `.`/`!`/`?` punctuation is ignored. Each accepted submission
  uses one turn. A word on the list scores 1, 2, 3, 5 or 8 points for 3, 4, 5,
  6 or 7 letters; any other buildable word is a miss. Letters not on the rack,
  words shorter than three letters and repeated submissions are rejected with
  an explanatory notice and cost no turn — nothing fails silently.
- `hint` (aliases `h`, `clue`) costs one turn and shows the length and opening
  letters of the longest unfound word. Each hint in a round reveals one more
  letter (never the whole word), up to 3 hints per round; further hints are
  rejected free, so hints cannot be farmed or used to burn turns.
- `shuffle` (aliases `s`, `shuf`, `mix`) reorders the rack for free, up to 8
  times per round, and never deals the best word face-up in order.
- `giveup` (aliases `give up`, `q`, `quit`, `surrender`, `forfeit`) ends the
  round early. `reset` (aliases `r`, `restart`, `redeal`, `retry`) redeals the
  same round setup, keeping the round number, banked total and streak and
  discarding only the current attempt. `help`/`?` lists the commands. The
  button row `[Hint] [Shuffle] [GiveUp] [Next] [Reset]` mirrors these.

Round 1 allows 20 turns and is won with at least 24 points. `next` (aliases
`n`, `continue`, `advance`) advances once the round is over — or banks the win
immediately once the target is reached, with no need to burn the remaining
turns. Each next round escalates: the target rises by 4 (24, 28, 32, 36, then
capped at 40 from round 5) and the turn limit falls by 1 (20 down to a floor
of 12 from round 9). The caps keep every rack winnable — even the thinnest
rack has 43 points in its twelve best words. Winning a round extends the
streak; losing resets it. The banked total carries across rounds.

The view always shows a goal line — points still needed, turns left and the
best unfound word's value — which turns into a `DANGER` line when the target
is mathematically out of reach or only three turns remain, naming the exits
(give up then next, or reset). The round ends when the turns run out, every
word on the list is found, or you give up. The ending shows the result, a
grade against the round target (S at target+16, A at +8, B at target, then
C/D/F for near misses), the best word, the words you missed, and the next
round's target and turn limit. Moves after the round ends explain the exits
instead of doing nothing. The best word and missed words stay hidden until
the round is over.

## Deal seed

`init(seed)` picks rack `seed % 8` and shuffles its letters with a xorshift
Fisher-Yates shuffle seeded by `seed XOR 6364136223846793005`; a shuffle that
leaves the best word in order is rotated by one letter. Round `r` deals rack
`(seed + r - 1) % 8`. Each `shuffle` command reshuffles with the seed and the
number of earlier shuffles. The same seed and moves always give the same
state.

## State and records

The canonical snapshot holds the seed and every accepted move, plus the found
words, misses, score, turns, result, round, total, streak and the current
notice, which must agree with a replay of the moves (the notice is stored
because rejected inputs set it without entering the history). Legacy snapshots
without round/total/streak/notice still restore, with the notice rebuilt from
the replay; mistyped optional fields and any snapshot whose stored fields
disagree with the replay — including a pre-escalation snapshot whose later
rounds relied on the old flat target/turns or on reset dropping progress —
fail closed to a fresh seed-zero deal. The public records hold the rack, the
player's own submissions, the score, the round's target and turn limit,
saturating turns left, hints/shuffles used and (once over) the grade; the word
list, the best word and the missed words stay out of them until the round is
over.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/anagram-arena/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/anagram-arena/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/anagram-arena/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/anagram-arena/stdio/build.sh
node pkgs/id/apps/anagram-arena/test-web.mjs
```

All game rules and transitions live in `game/Game.roc`; the three platform
entrypoints only expose that shared implementation.

## Manifest metadata (`app.toml`)

- **App:** `id = "anagram-arena"`, `name = "Anagram Arena"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/anagram-arena"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/anagram-arena-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`; 30 `expect` tests in `game/Game.roc`, plus `test-web.mjs`)
