# Roc chess world

A chess world program for `id`, sharing the platform in
`../../examples/roc-world` (slice 2 of #14862). The human plays white
against a deliberately weak AI playing black, under full chess
rules: legal move generation includes castling, en passant, and
promotion, and pseudo-legal moves are filtered by king safety, so
pins, discovered checks, and moving into check are all handled by
the one filter. Checkmate and stalemate end the game; a side to move
with no legal move loses if it is in check and draws if it is not.

The default AI (level 1) is weak on purpose — that is the acceptance bar,
not a bug. At level 1 it looks one ply ahead and scores a move only by
captured material, promotion bonus, and pawn advancement, with uniform
jitter of 0..40 and a 1-in-4 uniformly random blunder draw. `game/Game.roc`
also supports level 2 (halves the opponent's best reply capture, jitter
0..15, 1-in-10 blunder draw) and level 3 (subtracts the opponent's best
reply capture in full, jitter 0..5, no blunder draw); none of the levels
uses an opening book.

Everything is a pure function of the model and the event:
keystrokes are journaled like any other world input, the AI replies
inside the same `update` that completes the human's turn, and its
randomness comes from a xorshift PRNG carried in the model, so the
journal replays a game exactly. `update` routes host events by
their JSON `cap` field and everything else through `Key.parse`.
The game
is turn-based. Its default subscription is
`{"v":1,"subscribe":["players"],"requests":[]}`.

Controls: arrow keys or WASD move the cursor (brackets; green marks
the selected piece, yellow the cursor). Enter or Space selects a
piece and confirms a landing square; confirming on the selected
piece again deselects it. Confirming a pawn move onto the last rank
opens the promotion choice: Left/Right (or A/D) cycle queen, rook,
bishop, knight, and Enter confirms the promotion. Enter (or R)
starts a new game after a win, a loss, or a draw.

The board renders as text: uppercase letters are white pieces,
lowercase are black, a dot is an empty dark square.

The frame is data: `view`/`layout` render a `Screen` document, and
the shell paints it in whichever presentation mode the session
negotiated — alternate, primary (cursor moves, erase/rewrite), or
the low-write text mode from the #14861 harness slices. The game
never changes when the mode does.

Records are published as a 16-field JSON object (`choices`, `check`,
`white`, `black`, `phase`, `plies`, `turn`, `board`, `level`, `score`,
`last_move`, `material_white`, `material_black`, `white_player`,
`black_player`, and `app_result` containing `app_id`, `result_kind`,
`players`, `outcome`, and `summary`), so `id world records` and
`id world mirror` show the game state and can replicate it
peer-to-peer. Snapshots are the whole model as one JSON object —
board, castling rights, and en-passant target included — and
`restore` reads it back with per-field defaults and clamps; a board
that is not exactly 64 piece bytes falls back to the opening
position instead of trapping.

## Local replay

For a game driven entirely by recorded participant inputs, start with
the unsigned seed `18446744073709551615` (`18446744073709551615n` in
JavaScript). This preset requests no subscriptions and ignores host
events. Participant inputs claim seats under the usual turn rules.
Only local snapshots include `"local_only":1`. Restoring a local save
or starting another game in that session keeps the preset. All other
launch seeds and legacy saves retain the `players` subscription.

For a solo opening, participant 1 sends `e2e4` and the AI replies.
For two seats, participants 1 and 2 each send `[Up]` in that order
before playing `e2e4` and `e7e5` respectively.

## Two players

The world holds two seats, white and black. A participant's first
key takes the first open seat, white before black; with both seats
held, a third participant only watches. Turn order is enforced by the
world program, not the screen: keys from the side not to move, from a
watcher, or from the host change nothing, and a key that ends a turn
ends that player's input, so the rest of one event cannot move for the
opponent. An open seat is played by the weak AI, so one player alone
gets the single-player game above unchanged. When a seated player
leaves (a `players` presence event from the host), their seat opens,
the board says so, and the AI moves for that side at once if it was
their turn. The bottom row names who plays each side (`W:ann  B:AI`).

Two separate id processes play a whole game over the id network
with `pkgs/id/scripts/board-games-two-player.py` (#15111). It runs
both topologies, a host whose own player joins from the host's data
directory and a central server that two players join, and plays
checkers and chess to the end. After every move both players must
read the same records (seats, turn, board, plies). It also checks
that out-of-turn and watcher keys change nothing, that a player who
leaves hands the seat to the AI, and that a restarted host restores
the same records from its journal:

```sh
cd pkgs/id && python3 scripts/board-games-two-player.py --id-bin target/debug/id \
  --checkers-wasm apps/checkers/program/checkers.wasm \
  --chess-wasm apps/chess/program/chess.wasm
```

A later slice of #14862 adds the three-machine demonstration.

### Reuse a compiled board-game artifact

The `id roc game` workflow publishes both games in one
`board-games-<commit>` artifact. To verify an existing artifact again
without rebuilding either game (or the arcade game), manually dispatch
that workflow with **both** `source_run_id` and `source_artifact_id` from
its original successful build. Leave both blank for a fresh build.
For example, using IDs from a successful producer run:

```sh
gh workflow run id-roc-game.yml --repo developing-today/code --ref main \
  -f source_run_id=RUN_ID -f source_artifact_id=ARTIFACT_ID
```

The reuse run skips both compiler jobs, downloads that exact artifact
from the selected run, and records its source and wasm hashes in the
consumer summary. An expired/deleted artifact or a mismatched run/ID
fails the download; there is no fallback rebuild. This is only an
artifact-reuse check, not a live game or a server restart. The artifact
still contains wasm bundles, not an `id` executable; runtime provisioning
and the Actions/Blacksmith/laptop game remain outstanding under #15112.

## Build and test

```sh
# Run the 130 inline `expect` tests in game/Game.roc
roc test game/main.roc

cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

## Run

The usual local launcher is `id serve`. The simple raw-Wasm command below is
for local play; invitation sharing requires a signed app release to be active
in the named world. The share command fails closed if the host cannot verify
that release.

```sh
id serve --world --world-name chess --world-admin-token "$WORLD_ADMIN" --world-module program/chess.wasm
```

From the host's normal CLI, mint an invitation for that exact named world.
The command prints pasteable text and writes an equivalent QR SVG to the
user-selected path. A second client joins with only the invitation and can
write a private receipt after receiving the first snapshot:

```sh
id world invite "$HOST_NODE" --world chess --admin-token "$WORLD_ADMIN" \
  --name Ada --share --qr-svg ./chess-invitation.svg
id world join --invitation '<paste the invitation text>' --receipt ./join-receipt.json
# then: arrows/WASD, Enter to select and move
```

The create-only receipt records the world, publisher, signed release and join
command. It omits the bearer invitation and uses mode `0600` on Unix.

## Platforms, stdio, and browser WASM (`app.toml`)

`app.toml` declares `[app]` (`id = "chess"`, `name = "Chess"`,
`version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]`
(`mode = "adapter"`, `route = "/chess"`), and `[platforms]` with all 8 supported
platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`,
`roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "screen"`,
`line_mode = true`, `wasm_bundle = "web/chess-web.wasm"`, `purity = "impure"`,
and `permissions = ["players"]`.

The platform-agnostic game and its inline tests live in `game/Game.roc`,
shared across `program/main.roc` (`roc-world` for `id` CLI/server via `program/build.sh`),
`stdio/main.roc` (`roc-stdio` standalone CLI via `stdio/build.sh`), and
`web/main.roc` (`web/build.sh` and `../../examples/roc-web-wasm/` for direct browser execution):

```sh
cd web
ROC=/path/to/roc ZIG=zig ./build.sh
# Or build and stage chess via the multi-app browser builder (omit `chess` to build all apps):
bash ../../examples/roc-web-wasm/build-apps.sh chess

# Standalone stdio binary:
cd ../stdio
ROC=/path/to/roc ZIG=zig ./build.sh
```
