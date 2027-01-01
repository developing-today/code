# Nurikabe

A deterministic 7 by 7 Nurikabe puzzle for Plaza across `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Paint the sea so that every
island holds exactly one number and that many cells, all the sea is one
orthogonally connected piece, and no 2 by 2 block is all sea. After a solve,
`next` banks the net score and raises the level up to 12. Wrong marks
are strikes, hints are capped and cost points, and running out of strikes
or moves loses the puzzle.

## Controls

- `sea b3` paints row B, column 3 as sea, `dot b3` marks it as island and
  `clear b3` takes the mark off. Aliases work too: `water`/`flood` for sea,
  `island`/`land` for dot, `erase`/`blank`/`remove` for clear, and cells may
  be written `3b`. Input is case-insensitive and bracketed button labels
  (`[Hint]`) are accepted; everything is canonicalised (`sea B3`, `undo`,
  `hint`, `new`, `reset`) before it reaches the history tape or a snapshot.
- `b3` alone, or a primary pointer click (`type: "pointer"`, `event: "release"`,
  `button: "primary"`, `is_click: true`, `x >= 4`, `y >= 1`, mapping
  `col = (x - 4) / 2` and `row = y - 1`) on the cell in the text view, cycles
  it from unknown to sea to island and back.
- Tap the printed labels at `y = 15`. Spaces between labels are inactive.
  A fresh puzzle offers `hint check next help`. The row adds `undo` when
  there is a mark to undo and `reset` after a move. It removes `hint`
  once the allowance or the available sea cells run out. A solved puzzle
  offers `next reset help`. A lost puzzle offers `reset next help`.
- `check` (aliases `verify`, `status`) reports sea parts, pools, overfull
  and completed islands; `help` (aliases `?`, `commands`) repeats the
  command line. Neither spends a move nor enters the tape.
- `undo` (alias `back`) restores the previous mark and costs 5 points.
  Moves, strikes and hints remain spent. `hint` (alias `h`) paints one
  true sea cell and costs 30 points. You have three hints at level 1,
  two at level 2 and one thereafter.
- A wrong sea or island mark costs 15 points and adds a strike. Reaching
  five strikes at level 1, four at level 2 or three thereafter loses the
  puzzle. Exceeding the move budget without solving also loses it. The
  budget drops from 80 by five moves per level through level 9, then
  stays at 38. A loss costs 50 points and earns grade F. A solve earns
  S, A, B, C or D based on moves, hints and strikes.
- Correct sea cells earn 10 points each, completed islands earn 50 and
  solving earns 200. Wrong sea, pools and disconnected sea reduce that
  gross score. Overfull islands show `!`. The live score subtracts
  outstanding debt, with a minimum of zero. Only banking a solve pays
  down debt. Any remainder carries forward.
- `next` (aliases `new`, `skip`) advances to another puzzle. Leaving an
  unfinished puzzle counts as a loss and adds 50 debt. Leaving an
  already lost puzzle incurs no second charge. Both ease the difficulty
  by one level, down to level 1.
- `reset` (aliases `restart`, `retry`) deals a variant at the same level,
  keeps the bank and adds 25 debt. It records a loss for an unfinished
  attempt and discards any unbanked solve. An untouched board or the
  thousandth attempt refuses a reset.
- Unknown commands, extra words, marking a numbered cell, repeating a
  mark, undoing with an empty history and editing a finished puzzle
  produce an error notice. Refusals spend no move. The snapshot preserves
  the notice separately from the command history.

Inputs longer than 200 UTF-8 bytes are refused with the same notice.
Numbered cells cannot be marked. Unknown and island cells both count as
land for the win, so island marks are only notes. The `Islands` line counts,
for each number, the cells joined to it through other island marks.

## Generation

Each puzzle number seeds a xorshift generator that grows a hidden layout on a
grid of sea. It first seeds up to six islands and grows each toward two to five
cells, then turns cells of any remaining 2 by 2 block of sea into land,
preferring cells that extend a small island. A cell only becomes land when it
does not join two islands, keeps every island at eight cells or fewer and
leaves the sea in one piece. A layout that still has a block of sea after 200
picks is dropped and grown again. Each island's size is shown at its
lowest-numbered cell. The win check follows the rules rather than the hidden
layout, so any valid painting wins.

## State and records

`records()` ([`game/Game.roc`](game/Game.roc) `L874-914`) emits 27 top-level JSON keys: `app_id` (`"nurikabe"`), `seed` (number), `puzzle` (string),
`clues` (string[]), `cells` (string; each cell as a number, `#` for sea, `*` for an island mark,
or `.` for unknown), `islands` (string[]), `sea` (number), `sea_parts` (number), `pools` (number), `moves` (number),
`level` (number), `bank` (number), `hints` (number), `strikes` (number), `debt` (number), `attempt` (one-based number), `losses` (number),
`won` (boolean), `lost` (boolean), `grade` (string), `score` (number,
this puzzle), `total_score` (number, bank plus this puzzle), `message` (string), `board` (string),
`hash` (string), `history_length` (number), and `app_result` (`app_id: "nurikabe"`,
`result_kind: "puzzle"`, `players: ["player"]`, `outcome: "won" | "lost" |
"in_progress"`, `score` = bank plus this puzzle, `summary: "<sea> sea
cells, <moves> moves, level <level>"`). The hidden layout never appears in
the records or the view.

`snapshot` (`game/Game.roc:942-943`) wraps `snapshot_body` (`L918-919`, `HistorySave.write` JSON `version: 1` with `version`, `seed`,
`history` of canonicalised taped commands, and `hash`) with `HistorySave.with_note(..., "message", model.message)`. The hash binds
the puzzle, marks, and won flag plus the campaign state (level, bank, hints
used, lost, debt, zero-based attempt, and losses). Replacing a hint with a
free sea mark or claiming a banked score invalidates the saved hash.
`restore` (`L945-953`) validates all four required body fields (`version == 1`, numeric `seed`, array `history`, and `hash`), replays `history`
from `init(seed)` requiring every step to change state and `rebuilt.history ==
history`, verifies `hash`, and preserves `"message"` only when `Str.count_utf8_bytes(message) <= 240` and `snapshot(kept) == text`. Snapshots written before levels existed
(hints taped as plain `sea <cell>`, reset untaped, old hash) still restore:
if the current hash fails, `restore` retries against the legacy hash and
takes the campaign state from replaying the tape. On any other failure it
falls back to `init(0)`.

## Manifest and capabilities

In `app.toml`, `nurikabe` declares `version = "0.1.0"`, `primary_genre = "puzzle"`,
`genres = ["puzzle", "logic"]`, `[program]` (`kind = "roc-world"`, `source = "program/"`), `route = "/nurikabe"` (`mode = "adapter"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`,
`line_mode = true`, `wasm_bundle = "web/nurikabe-web.wasm"`, `purity = "pure"`,
and `permissions = []`. `wants` (`game/Game.roc:846-847`) returns
`{"v":1,"subscribe":[],"requests":[]}`.

## Build and test

Run these commands from the repository root on remote CI. The game
module contains 36 `expect` checks.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/nurikabe/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/program/build.sh
node pkgs/id/apps/nurikabe/test-web.mjs
```

The build scripts emit `program/nurikabe.wasm`, `web/nurikabe-web.wasm`, and
`stdio/nurikabe-stdio`. `test-web.mjs` plays random marking sessions on five
seeds, paints the hidden sea to win, deals new puzzles and tries illegal input,
comparing the browser build with an independent JavaScript port after every
command. It also checks the active buttons, exact command history,
saved notices, retry variants, debt payments and the bank after a win.
