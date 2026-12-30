# Anagram Arena

A deterministic single-player anagram round for Plaza on `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Each deal shows a seeded,
shuffled rack of seven letters. Build words of three or more letters from the
rack, using each letter no more often than the rack holds it. The word list for
each rack is bundled in `game/Game.roc`, so play is offline and deterministic.

## Rules and controls

- Type a word, or `guess WORD` (also `play`/`submit`/`try WORD`).
  Commands are canonicalised: either case, surrounding brackets/quotes (a
  copied button label like `[hint]` works verbatim), underscores as spaces
  and trailing `.`/`!`/`?` are ignored. Each accepted submission uses one
  turn. A word on the list scores 1, 2, 3, 5 or 8 points for 3, 4, 5, 6 or 7
  letters; any other buildable word is a miss. Letters not on the rack,
  words shorter than three letters and repeated submissions are rejected
  with an `ERROR:` line and cost no turn; state refusals (locked `next`,
  spent hints/shuffles, moves after the end) answer `NOTICE:` and also
  consume nothing — nothing fails silently.
- `hint` (aliases `h`, `clue`) costs one turn plus 2 **debt** and shows the
  length and opening letters of the longest unfound word. Each hint in a
  round reveals one more letter (never the whole word), up to 3 per round.
  Debt is deducted from the gross score to give the net score that must
  reach the target, and both the debt and the spent hint count survive
  `reset`, so hints cannot be farmed by redealing.
- `shuffle` (aliases `s`, `shuf`, `mix`) reorders the rack for free, up to 8
  times per attempt, and never deals the best word face-up in order.
- `giveup` (aliases `give up`, `q`, `quit`, `surrender`, `forfeit`) ends the
  round early. `reset` (aliases `r`, `restart`, `redeal`, `retry`) redeals
  the same round and level on the **next rack in the cycle** — never the
  rack whose answers may just have been revealed — for +1 debt, keeping the
  banked total, streak and hint debt and discarding only the current
  attempt. Resetting an already-fresh rack is a free `NOTICE:` no-op, so the
  rack cannot be cycled for free either. Total debt is capped at 12 so a
  round always stays winnable. `help`/`?` lists the commands.
- The view's `Buttons:` row is state-aware and every label is exactly a
  typed command: e.g. `Buttons: [hint] [shuffle] [giveup] [reset] [help]`
  mid-round, `[next]` appears only once the target is bankable or the round
  is over, and spent `hint`/`shuffle` buttons disappear. The text box and
  terminal accept the same commands.

Level 1 allows 20 turns and is won with at least 24 **net** points. `next`
(aliases `n`, `continue`, `advance`) advances once the round is over — or
banks the win immediately once the net target is reached, with no need to
burn the remaining turns; banking adds the net score to the total and
clears the debt. Winning raises the level: the target rises by 4 per level
(24, 28, 32, 36, then capped at 40 from level 5) and the turn limit falls by
1 (20 down to a floor of 12 from level 9). Losing **eases** the level back
down (floor 1) on a fresh rack instead of always getting harder. The caps
keep every rack winnable — even the thinnest rack has 43 points in its
twelve best words. Winning extends the streak; losing resets it. The banked
total carries across rounds.

The view always shows a `GOAL:` line — net points still needed, turns left
and the best unfound word's value — which turns into a `DANGER:` line when
the target is mathematically out of reach or only three turns remain,
naming the exits (give up then next, or reset). The round ends when the
turns run out, every word on the list is found, or you give up. The ending
shows the result, gross/debt/net, a grade of the net score against the level
target (S at target+16, A at +8, B at target, then C/D/F for near misses),
the best word, the words you missed, and whether the next round escalates or
eases. Moves after the round ends explain the exits instead of doing
nothing. The best word and missed words stay hidden until the round is over.

## Deal seed

`init(seed)` picks rack `seed % 8` (seed 0 keeps the legacy first rack) and
shuffles its letters with a xorshift Fisher-Yates shuffle seeded by
`seed XOR 6364136223846793005`; a shuffle that leaves the best word in order
is rotated by one letter. Round `r` deals rack `(seed + r - 1 + shift) % 8`,
where `shift` counts redeals, so reset rotates the rack instead of replaying
it. Each `shuffle` command reshuffles with the seed and the number of
earlier shuffles. The same seed and moves always give the same state.

## State and records

The canonical snapshot holds the seed and every accepted move, plus the found
words, misses, score, turns, result, round, level, debt, rack shift, total,
streak and the current notice, which must all agree with a replay of the
moves — a forged score, debt, level or shift, a mistyped field, or an
unreachable history fails closed to a fresh seed-zero deal. The notice is
stored because rejected inputs set it without entering the history, but is
only honoured when it matches the replay or is an `ERROR:`/`NOTICE:`/`Commands:`
line. Legacy snapshots without round/total/streak/notice/level/debt/shift
still restore when their history is reachable under current rules, with the
missing fields derived from the replay (a legacy reset now rotates the rack
and adds debt, and a legacy loss now eases the level, so histories that
farmed hint/reset or relied on the old flat escalation fail closed). The
public records hold the rack, the player's own submissions, gross/net score
and debt, level, the level's target and turn limit, saturating turns left,
hints/shuffles used and (once over) the grade; the word list, the best word
and the missed words stay out of them until the round is over.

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

## Host ABI & Platform Contracts

`app.toml` declares `id = "anagram-arena"`, `name = "Anagram Arena"`, `version = "0.1.0"`, `primary_genre = "word"`, `genres = ["word", "puzzle"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/anagram-arena"`, and `[platforms]` supporting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/anagram-arena-web.wasm"`, `purity = "pure"`, `permissions = []`).

- **Host ABI & WANTS Protocol**: `game/Game.roc` exports the 8-field `program = { init, update, view, layout, records, wants, snapshot, restore }` record conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), with `game/Game.roc:549` declaring `wants = |_model| "{}"` (matching `purity = "pure"`, `permissions = []`) and 37 inline `expect` checks (plus `test-web.mjs`).
- **Adapter Bindings**: `program/main.roc` and `web/main.roc` both export `program = Game.program` (building `program/anagram-arena.wasm` and `web/anagram-arena-web.wasm`), while `stdio/main.roc` exports `program = Game.stdio_program` (building `stdio/anagram-arena-stdio`).
