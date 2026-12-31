# Mexican Train (mexican-train)

Mexican Train dominoes on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with a double-twelve set for two to four seats. Each seat builds its own train from the centre double, anyone may play on the Mexican train, a seat that cannot play opens its train with a marker, and doubles must be covered before anything else is played. The pips left in a hand count against it, and the lowest total after the last round wins.

The app is pure: it reads no clock and no random source. Each round's tiles are shuffled from the match seed and the round number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a round goes

1. A double-twelve set has 91 tiles. Round one starts from the 12-12 in the centre, round two from the 11-11, and so on down to the 0-0 in round thirteen.
2. Each seat draws fifteen tiles and the rest is the boneyard. `p1` plays first in round one, `p2` in round two, and so on round the table.
3. Every seat owns a train that starts at the centre double, and there is one Mexican train, `mex`, open to everyone. A seat may always play on its own train and on the Mexican train, and on another seat's train only while that train carries a marker.
4. A turn plays one tile whose pip matches the open end of a train: `play <tile> [train]`. With no train named, the tile goes on the seat's own train.
5. A double must be covered before any other tile is played anywhere. The seat that played it plays again to cover it, and if it cannot, the next seat must.
6. A seat with no play draws one tile with `draw`. If it still cannot play, `pass` ends the turn and puts a marker on its train. The marker stays until that seat plays on its own train again. With an empty boneyard a seat with no play passes at once.
7. The round ends when a seat plays its last tile, or when the boneyard is empty and no seat can play. Every seat adds the pips left in its hand to its total.

A match is thirteen rounds. `new <seed> <players> <rounds>` starts a match for two to four seats and, for a shorter game, fewer rounds (still starting from the 12-12). After the last round the lowest total wins, and equal lowest totals tie.

`solo` (or `cpu`) makes every seat after `p1` a computer seat and puts the viewer on `p1`; `solo` again returns to hotseat. Solo is a setup choice locked once a move is made or another seat's hand has been viewed on this deal (`solo_peeked`), so a computer hand can never be peeked at by toggling cpu off and switching viewer, nor read first in hotseat and then turned on; a fresh deal viewed as `p1` clears the lock. A computer seat plays at the match's cpu level — level 1 sheds its highest-pip legal tile (a small bonus for its own train and for doubles), level 2 also values continuations and clearing its own marker, and level 3 also avoids a double it cannot cover from its own hand — choosing from its own hand and the public trains only at every level, and its moves are recorded like a human seat's. `hint` and `auto` advise at level 3. `hint` names your best play with the pips it sheds and how many legal plays you have (or draw, pass, or who you are waiting for), capped at three hints a seat a round; `auto` makes that move for you. Hint and auto help lowers the p1 grade shown at the end (S/A/B/C for a win by margin a round, C/D for a tie, D/F for a loss), so an `auto`-farmed result cannot grade top. `next` starts another match (seed + 1, same players, rounds and cpu level, cpu mode and viewer kept) once one is done, `rematch` (or `again`) instead escalates the table — two more rounds up to the full thirteen, then one more seat up to four, and the cpu level rises on every rematch (strategy saturates at level 3, the level keeps counting), so even the full table escalates — and `reset` (or `restart`) redeals the same table at any time (seed + 1, players, rounds, cpu mode and level and viewer kept). Resetting abandons the match and breaks the p1 win streak, so neither a losing table nor an unloved deal can be redealt until it suits while a streak stays alive. A p1 win streak (shown in the view, records and status line, reset by a loss or tie, by `reset`, and by `new` with its chosen seed) carries across `next` and `rematch`. The table view states `SCORE:` (every seat's total, lowest wins, plus the cpu level in solo), `GOAL:` (lowest total after the last round, and how many rounds remain) and `DANGER:` (a double to cover, a seat down to one tile, a low boneyard, the final round, your gap to the leader or the pips your hand risks — public facts only for a spectator), your standing, your playable tiles on your turn, the leader, a result line with the winning margin and grade once done, warnings, and a state-aware `Buttons: [...] [...]` row whose labels work typed exactly in any case (the deck controls are built from the same label list, in the same order, so they cannot drift): only commands that work right now are offered — `draw`/`pass` only when they are the move, `hint` only while hints last, `solo` only before the first move, and after a win `rematch` leads while after a loss `next` does. Commands are case-insensitive (`Play 12-3 MEX` works), extra words are rejected rather than ignored, and every rejection keeps its stable `ERROR: <code>`, explains what to do instead, and changes nothing at all — not even the step count. Play, draw and pass messages report tiles left, one-tile warnings, whether a draw opened a play (never naming the drawn tile), and a train opening.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p4` or `as spectator`.

- A seat sees its own hand, its standing and its playable tiles. Other hands appear only as tile counts, and the boneyard only as a count. A spectator sees no hand, standing or playable line at all.
- In solo mode the viewer is `p1` or spectator: `as` a computer seat is refused (`cpu_seat_hidden`), so a computer hand is never shown.
- The trains, their markers, the double waiting to be covered and the scores are public.
- Records carry the trains, counts, scores, grade, hint/auto counts and the journal, never a tile in a hand or in the boneyard. A hint names a tile still in a hand, so hint text is redacted from both records and snapshots. A drawn tile is never named outside its own hand. When a new round is dealt the journal drops the lines that named a tile (plays and the old centre), since the redealt set may hide those tiles again; draws, passes and round scores stay.
- A snapshot is the seed, the number of seats and rounds, and the accepted moves. A restore replays them, so every hand is always the one the seed dealt, and a move list that does not replay is refused. Forged counters are bounded and refused past the bound: streak at most 999 and consistent with a finished match, steps at most 1000000, the packed per-round hint count under 256 and never past the total hint count, total hints at most three a seat a round, autos at most the move count, cpu level 1 to 99, a cpu match that was peeked at refused, and the saved message restricted to forms the app itself writes (never a raw hint naming a tile) and length-capped, as is each move.

## Commands

| Command                                                                                                                                          | Effect                                                                                                       |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| `solo`, `cpu` (`single`, `computer`)                                                                                                             | Toggle computer seats after `p1` before the first move and before viewing another hand (viewer becomes `p1`) |
| `as p1\|p2\|p3\|p4\|spectator` (`watch`)                                                                                                         | Choose the viewer                                                                                            |
| `play <tile> [mine\|mex\|mexican\|p1..p4]` (`put`/`place`/`lay`/`drop`; `me`/`my`/`own` for your train, `centre`/`middle` for the Mexican train) | Play a tile on a train (your own by default)                                                                 |
| `draw` (`d`)                                                                                                                                     | Draw from the boneyard when you have no play                                                                 |
| `pass` (`skip`)                                                                                                                                  | End a turn with no play and put out your marker                                                              |
| `hint` (`suggest`)                                                                                                                               | Name your best play and pips shed, or draw / pass / waiting (3 a seat a round)                               |
| `auto` (`autopilot`)                                                                                                                             | Make your best play, or draw, or pass (lowers the grade)                                                     |
| `rematch` (`again`, `replay`)                                                                                                                    | After a match is done, escalate: +2 rounds to 13, then +1 seat to 4, cpu level +1 (seed + 1, streak kept)    |
| `next`                                                                                                                                           | After a match is done, start another at the same table and cpu level (seed + 1, streak kept)                 |
| `reset` (`restart`)                                                                                                                              | Redeal the same table any time (seed + 1, setup and cpu level kept, streak broken)                           |
| `new <seed> [players] [rounds]`                                                                                                                  | Start a new match for 2 to 4 seats, 1 to 13 rounds (streak reset)                                            |
| `help` (`?`, `h`, `commands`), `quit`                                                                                                            | Show the commands, or end the session                                                                        |

Aliases are canonicalised before anything is recorded: `put 12/3 mexican` is kept in the move list as `play 12-3 mex`, so snapshots only ever hold canonical moves.

Records and snapshots carry `cpu`, `cpu_level`, `peeked`, `streak`, `hint_pack`, `hint_total` and `autos` (records also carry `grade`); a snapshot from before any of them has none and restores with cpu off at level 1, unpeeked (unless its viewer is another seat), streak 0 and no hints or autos. Seeds run 1 to 1000000006; a larger seed is refused rather than silently aliased. Computer moves are in the snapshot's move list, so restore replays a solo match exactly.

Tiles are written as two pips, either way round, with a dash or another separator: `12-5`, `5-12`, `12/5`, `12.5`, `12x5`.

## Build and test

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mexican-train/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mexican-train/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mexican-train/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mexican-train/stdio/build.sh
```

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against [`core/App.roc`](core/App.roc) and the platform adapters:

- **Identity & genres:** `id = "mexican-train"`, `name = "Mexican Train"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "tabletop"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/mexican-train"`)
- **Supported platforms:** [`roc-world`](../../examples/roc-world/ABI.md), [`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio`](../../examples/roc-stdio/README.md), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mexican-train-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` at [`core/App.roc`](core/App.roc):187 per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); 35 inline `expect` checks)
- **Adapter bindings:** `program/main.roc` and `web/main.roc` export `App.program`; `stdio/main.roc` exports `App.stdio_program`

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`58641938f86a`) on `2026-12-30T19:13:07Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "mexican-train"`, `name = "Mexican Train"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/mexican-train"`, `wasm_bundle = "web/mexican-train-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
  - [`core/App.roc`](core/App.roc) exports `program` (`core/App.roc:110`) and `stdio_program` (`core/App.roc:117`), implements `wants = |_model| "{}"` (`core/App.roc:186-187`), and contains `35` inline `expect` assertions (`core/App.roc:1445-1908`); zero code-level manifest drift observed.
