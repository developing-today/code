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

`solo` (or `cpu`) makes every seat after `p1` a computer seat and puts the viewer on `p1`; `solo` again returns to hotseat. A computer seat plays its highest-pip legal tile (a small bonus for its own train and for doubles), choosing from its own hand and the public trains only, and its moves are recorded like a human seat's. `hint` names your best play (or draw, pass, or who you are waiting for), `auto` makes that move for you, and `next` starts another match (seed + 1, same players and rounds, cpu mode and viewer kept) once one is done. The table view names the leader (lowest score), warns about any seat down to one tile, and carries a `[Solo] [Hint] [Auto] [Draw] [Pass] [Next]` button row.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p4` or `as spectator`.

- A seat sees its own hand. Other hands appear only as tile counts, and the boneyard only as a count. A spectator sees no hand at all.
- In solo mode the viewer is `p1` or spectator: `as` a computer seat is refused (`cpu_seat_hidden`), so a computer hand is never shown.
- The trains, their markers, the double waiting to be covered and the scores are public.
- Records carry the trains, counts, scores and the journal, never a tile in a hand or in the boneyard. A drawn tile is never named outside its own hand.
- A snapshot is the seed, the number of seats and rounds, and the accepted moves. A restore replays them, so every hand is always the one the seed dealt, and a move list that does not replay is refused.

## Commands

| Command                           | Effect                                             |
| --------------------------------- | -------------------------------------------------- |
| `solo`, `cpu`                     | Toggle computer seats after `p1` (viewer becomes `p1`) |
| `as p1\|p2\|p3\|p4\|spectator`    | Choose the viewer                                  |
| `play <tile> [mine\|mex\|p1..p4]` | Play a tile on a train (your own by default)       |
| `draw`                            | Draw from the boneyard when you have no play       |
| `pass`                            | End a turn with no play and put out your marker    |
| `hint`                            | Name your best play, or draw / pass / waiting      |
| `auto`                            | Make your best play, or draw, or pass              |
| `next`                            | After a match is done, start another (seed + 1)    |
| `new <seed> [players] [rounds]`   | Start a new match for 2 to 4 seats, 1 to 13 rounds |
| `help`, `quit`                    | Show the commands, or end the session              |

Records and snapshots carry a `cpu` flag; a snapshot from before cpu mode has none and restores with it off. Computer moves are in the snapshot's move list, so restore replays a solo match exactly.

Tiles are written as two pips with a dash, either way round: `12-5` or `5-12`.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/mexican-train/core/main.roc
bash apps/mexican-train/program/build.sh
bash apps/mexican-train/web/build.sh
bash apps/mexican-train/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/mexican-train/app.toml` (`id = "mexican-train"`, `version = "0.1.0"`, `route = "/mexican-train"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mexican-train-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (21 `expect` checks via `roc test pkgs/id/apps/mexican-train/core/main.roc`)
