# Battleship (battleship)

Two-player Battleship for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, and the first app of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source, so the same commands give the same game on every platform.

## Manifest (`app.toml`)

- **App**: `id = "battleship"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/battleship"`, `wasm_bundle = "web/battleship-web.wasm"`
- **Platforms & Capabilities**: `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc:162` returns `wants = |_model| "{}"`, conforming to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); 75 inline `expect` checks in `core/App.roc`)

## How a game goes

1. Each seat places its five ships on a 10 by 10 grid, by hand with `place` or with a seeded `auto` placement. For a one-player game, `cpu [seed]` (alias `solo`) gives seat p2 to a deterministic CPU that auto-places, commits, and fires back after every human shot, hunting on a checkerboard and targeting neighbours of its unsunk hits. The human stays p1 and cannot take the p2 view, so the CPU fleet stays hidden exactly as a human opponent's would. `cpu off` during setup returns p2 to a human.
2. `ready <salt>` commits the placement as the SHA-256 of `salt|layout`. Once both seats have committed, play starts and neither placement can change.
3. The seat on turn fires with `fire <coord>`. The answer is a hit, a miss or the name of the ship sunk.
4. The game ends when one fleet is sunk, with a match score and an S-F grade (hits, sunk ships, misses and surviving ships; a loser grades at most D). `reveal` then recomputes both commitments from the stored salts and placements and reports each as `ok` or `mismatch`.
5. `next` is the escalating step. After a CPU win it banks the match score and raises the level: from level 2 the CPU hunts parity cells by neighbour density, and from level 3 it also opens with a salvo of level-2 shots (capped at 4) before p1 fires. After a CPU loss it retries the same level with a fresh CPU seed. In two-player games `next` raises the level and swaps who fires first. Fleets are kept either way; both seats ready again.
6. `reset` keeps both placed fleets (uncommitted) and advances the CPU seed, so a fleet that has been seen can never be farmed again; an unbanked win score is lost. Resetting a CPU game in play is a forfeit and records a loss, so it cannot dodge one. `clear` empties your uncommitted fleet during setup.

Every view carries `GOAL:`, `DANGER:` and `SCORE:` lines plus a state-aware `Buttons:` row whose labels are exactly the commands to type, for the default-controls deck, text box or Quake terminal. The suggested `fire` button is worked out only from the shooter's own shot outcomes (finish unsunk hits, then hunt the checkerboard); a second fire button offers the plain row-major sweep. Junk input — wrong argument counts, non-numeric seeds — is a loud `ERROR:` and changes nothing but the message. Restored snapshots are validated against the board rules (legal layouts, commitments that recompute, shot counts that match the phase and turn, winners and reveals earned by the shots), so a forged snapshot restores as a fresh game with an error instead of a free win. Legacy snapshots without the campaign fields restore at level 1.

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
| `cpu [seed]`, `solo [seed]`   | CPU takes p2 (seeded); `cpu off` returns it during setup   |
| `as p1\|p2\|spectator`        | Choose the viewer                                          |
| `place <ship> <A1..J10> h\|v` | Place or move a ship during setup (case-insensitive)       |
| `auto [seed]`                 | Place the whole fleet from a seed; no seed re-rolls        |
| `clear`                       | Empty your uncommitted fleet during setup                  |
| `ready <salt>`                | Commit the placement; the salt is 8 to 64 of `a-z 0-9 - _` |
| `fire <A1..J10>`              | Fire at the other grid, on your turn                       |
| `reveal`                      | After the game, check both commitments (idempotent)        |
| `next`                        | After the game: bank score and level up, or retry          |
| `reset`                       | Keep fleets, fresh CPU seed; in play vs CPU it forfeits    |
| `help`, `quit`                | Show the commands, or end the session                      |

The `ready salt-one-11` button is a convenience for deck play; for a serious two-player game type your own private salt instead, since a known salt weakens the commitment against layout guessing.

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

## Build and test

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/battleship/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/battleship/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battleship/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battleship/stdio/build.sh
```

The standalone build scripts emit `program/battleship.wasm` and
`web/battleship-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
`wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`;
`web/build.sh` also checks `wasm_size_budget`), plus the native
`stdio/battleship-stdio` binary (`--target=x64musl`).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` at `core/App.roc:105`) targeting the Wasm32 8-callback Plaza
  ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, bundle `web/battleship-web.wasm`) targeting the Web Wasm ABI
  v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:112`) targeting the native `x64musl`
  3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `core/App.roc:162` returns `"{}"` (no live
  subscriptions or capability requests), matching `purity = "pure"` and
  `permissions = []` in `app.toml` under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (75 inline `expect` checks in `core/App.roc`).
