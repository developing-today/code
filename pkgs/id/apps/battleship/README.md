# Battleship (battleship)

Two-player Battleship for `roc-world`, `roc-web-wasm`, `roc-stdio`, and the text/network surfaces declared in `app.toml`, and the first app of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source, so the same commands give the same game on every platform.

## Architecture & platforms

- Pure game logic: `core/App.roc` (exported via `core/main.roc`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (bundle: `web/battleship-web.wasm`, web adapter route: `/battleship`)
- `roc-stdio` line target: `stdio/main.roc` (`App.stdio_program`)
- Supported platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & manifest metadata: `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`

## How a game goes

1. Each seat places its five ships on a 10 by 10 grid, by hand with `place` or with a seeded `auto` placement.
2. `ready <salt>` commits the placement as the SHA-256 of `salt|layout`. Once both seats have committed, play starts and neither placement can change.
3. The seat on turn fires with `fire <coord>`. The answer is a hit, a miss or the name of the ship sunk.
4. The game ends when one fleet is sunk. `reveal` then recomputes both commitments from the stored salts and placements and reports each as `ok` or `mismatch`.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A seat sees its own fleet with the shots fired at it, and only the results of its own shots on the other grid.
- A spectator sees shot results on both grids and no ships.
- A sunk ship shows its letter to the shooter. Other ships stay hidden until the reveal.
- Records carry the commitments, shot counts and the journal, never a placement. The placements enter the journal only at the reveal.

The commitment is a plain SHA-256 in Roc, checked against the FIPS 180-2 test vectors.

## Commands

| Command                       | Effect                                                     |
| ----------------------------- | ---------------------------------------------------------- |
| `as p1\|p2\|spectator`        | Choose the viewer                                          |
| `place <ship> <A1..J10> h\|v` | Place or move a ship during setup                          |
| `auto <seed>`                 | Place the whole fleet from a seed                          |
| `ready <salt>`                | Commit the placement; the salt is 8 to 64 of `a-z 0-9 - _` |
| `fire <A1..J10>`              | Fire at the other grid, on your turn                       |
| `reveal`                      | After the game, check both commitments                     |
| `reset`                       | Start a new game (preserving the current `viewer`)         |
| `help`, `quit`                | Show the commands, or end the session                      |

Ships are the carrier (5), battleship (4), cruiser (3), submarine (3) and destroyer (2). Rows are letters A to J and columns are numbers 1 to 10.

## Grid symbols

| Symbol      | Meaning                                     |
| ----------- | ------------------------------------------- |
| `C B R S D` | Your ship, or a sunk ship on the other grid |
| `c b r s d` | A ship shown by the reveal                  |
| `X`         | Your hit on a ship not yet sunk             |
| `*`         | A hit on your own ship                      |
| `o`         | A miss                                      |
| `.`         | Water, or a square you cannot see           |

## Protocol surface (`wants`, `records`, `snapshot`)

- `wants`: `"{}"` (pure; no host subscriptions or capability requests)
- `records`: JSON object containing `app_id` (`"battleship"`), `viewer`, `phase`, `winner`, `commits`, `shots`, `journal`, `steps`, `last_msg`, and `app_result` (`app_id: "battleship"`, `result_kind: "match"`, `players: ["p1", "p2"]`, `outcome`: `"in_progress"` or winner).
- `snapshot` / `restore`: JSON object (`"v": "BSHIP1"`) storing `viewer`, `phase`, `turn`, `winner`, `revealed`, `steps`, `last_msg`, `journal`, and `seats` (`name`, `layout`, `shots`, `salt`, `commit`).

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/battleship/program/main.roc
bash apps/battleship/program/build.sh
bash apps/battleship/web/build.sh
bash apps/battleship/stdio/build.sh
```
