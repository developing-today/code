# Nurikabe

A deterministic 7 by 7 Nurikabe puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Paint the sea so that every
island holds exactly one number and that many cells, all the sea is one
orthogonally connected piece, and no 2 by 2 block is all sea. Solving banks
the score; `next` raises the level and tightens the budgets. Wrong marks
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
- The declared button row is state-appropriate and every label works typed
  or tapped (pointer row `y = 15`, or the legacy compact row `y = 8`, with
  column ranges matching the printed labels):
  - solving: `Buttons: [Hint] [Check] [Undo] [Next] [Reset] [Help]`
  - solved: `Buttons: [Next] [Reset] [Help]`
  - lost: `Buttons: [Reset] [Next] [Help]`
- `check` (aliases `verify`, `status`) reports sea parts, pools, overfull
  and completed islands; `help` (aliases `?`, `commands`) repeats the
  command line. Neither spends a move nor enters the tape.
- `undo` (alias `back`) takes back the last mark change; it does not refund
  strikes. `hint` (alias `h`) paints one true sea cell, capped per puzzle
  (3 at level 1, 2 at level 2, 1 after) and costing 30 points each, so it
  cannot spam-solve.
- A wrong sea or island mark is a strike (-15 points, called out in the
  message). The strike budget is 5 at level 1, 4 at level 2, then 3; the
  move budget is 80 at level 1, dropping 5 per level to a floor of 50.
  Reaching the strike budget, or passing the move budget unsolved, loses
  the puzzle (grade F). The view always carries a `GOAL:` line and a
  `Danger:` line that escalates to `DANGER:` one strike or ten moves from
  losing, and shows the letter grade (S/A/B/C by moves, hints and strikes)
  once solved.
- Live score: +10 per correct sea cell, +50 per completed island, +200 for
  the solve; wrong sea, pools, split sea, hints and strikes cost points.
  Pool and island-overfull moves are called out in the message line, and
  overfull islands show `!` in the Islands line.
- `next` (aliases `new`, `skip`) deals the next puzzle one level up: after
  a solve it banks the puzzle score first; abandoning an unsolved or lost
  puzzle banks nothing. `reset` (aliases `restart`, `retry`) retries the
  same puzzle at the same level, preserving the banked score (an unbanked
  solve is given up).
- Unknown commands, extra words, marking a numbered cell, repeating a mark,
  undoing with nothing to undo, and playing after the puzzle is solved or
  lost are all refused with a visible notice in the message line. Refusals
  spend no move and are not taped, so a snapshot taken after a notice
  restores to the last taped state (the notice itself is not preserved).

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

`records()` emits JSON containing `app_id` (`"nurikabe"`), `seed`, `puzzle`,
`clues`, `cells` (each cell as a number, `#` for sea, `*` for an island mark,
or `.` for unknown), `islands`, `sea`, `sea_parts`, `pools`, `moves`,
`level`, `bank`, `hints`, `strikes`, `won`, `lost`, `grade`, `score`
(this puzzle), `total_score` (bank plus this puzzle), `message`, `board`,
`hash`, `history_length`, and `app_result` (`app_id`,
`result_kind: "puzzle"`, `players: ["player"]`, `outcome: "won" | "lost" |
"in_progress"`, `score` = bank plus this puzzle, `summary: "<sea> sea
cells, <moves> moves, level <level>"`). The hidden layout never appears in
the records or the view.

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`,
`history` (every taped command, canonicalised), and `hash`. The hash binds
the puzzle, marks and won flag plus the campaign state (level, bank, hints
used, lost), so editing the tape to turn a hint into a free sea mark or to
claim a banked score no longer verifies. `restore` validates all four
fields (`version == 1`, numeric `seed`, array `history`), replays `history`
from `init(seed)` requiring every step to change state and `rebuilt.history ==
history`, and verifies `hash`. Snapshots written before levels existed
(hints taped as plain `sea <cell>`, reset untaped, old hash) still restore:
if the current hash fails, `restore` retries against the legacy hash and
takes the campaign state from replaying the tape. On any other failure it
falls back to `init(0)`.

## Manifest and capabilities

In `app.toml`, `nurikabe` declares `version = "0.1.0"`, `primary_genre = "indie"`,
`genres = ["indie", "strategy"]`, `[program]` (`kind = "roc-world"`, `source = "program/"`), `route = "/nurikabe"` (`mode = "adapter"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`,
`line_mode = true`, `wasm_bundle = "web/nurikabe-web.wasm"`, `purity = "pure"`,
and `permissions = []`. `wants` returns `{"v":1,"subscribe":[],"requests":[]}`.

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 25 `expect` checks):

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
command. That JavaScript port must be updated for the level/bank/strike/hint
mechanics, the new view lines (`GOAL:`, `Danger:`/`DANGER:`, `Buttons:`),
the changed messages and records fields, and the new hash before it will
pass again.
