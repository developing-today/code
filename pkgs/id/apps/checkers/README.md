# Roc checkers world

A checkers world program for `id`, sharing the platform in
`../../examples/roc-world` (slice 1 of #14862). The human plays red
against a deliberately weak AI playing black, under full
English-draughts rules: captures are forced, multi-jumps are single
moves, a man that reaches the far row is crowned and the turn ends,
and kings move and capture in both directions. A side with no pieces
or no legal move loses.

The AI is weak on purpose — that is the acceptance bar, not a bug.
It looks exactly one ply ahead and scores a move only by the material
it captures this turn, plus a small bonus for crowning and a whisper
for advancing a man. Uniform jitter of 0..40 rides on every score,
and one draw in four ignores the scores entirely and plays a
uniformly random legal move. It never checks whether the piece it
just moved can be recaptured, never looks at the opponent's threats,
and has no opening book. A beginner is genuinely hampered; anyone
good at checkers — plenty of 6-year-olds — beats it easily.

Everything is a pure function of the model and the event: keystrokes
are journaled like any other world input, the AI replies inside the
same `update` that completes the human's turn, and its randomness
comes from a xorshift PRNG carried in the model, so the journal
replays a game exactly. `update` routes host events by their JSON
`cap` field and everything else through `Key.parse`. The game
is turn-based. Its default subscription is
`{"v":1,"subscribe":["players"],"requests":[]}`.

Controls: arrow keys or WASD move the cursor (brackets; green marks
the selected piece, yellow the cursor). Enter or Space selects a
piece and confirms a landing square; confirming on the selected
piece again deselects it. A piece with a jump must take it, and a
multi-jump must be finished — mid-chain the selection is locked to
the jumping piece. Enter (or R) starts a new game after a win or a
loss. A move may also be typed as coordinates (from-square then
landing-square).

The frame's last row is a verbatim, state-aware `Buttons:` row: the
exact text commands valid right now, the same strings in the text
box, the terminal and the default-controls deck. It lists cursor
letters that would move, `enter` while it would do something,
`hint` while hints remain, `easy`/`medium`/`hard` before the first
ply, and `reset` — or `next reset` once the game has ended.
Difficulty locks after the first ply, so it cannot be lowered to
steal a win or raised to lower par at the end. Junk, extra
arguments and currently-invalid commands are a loud `ERROR` with no
state change beyond the note (watchers and the side not to move
stay silent). There is no undo.

Above the board the frame carries `GOAL:`/`DANGER:`/`SCORE:`/
`GRADE:` lines. Grade points are 1000 plus the campaign side's
score margin (red, unless only black is seated) minus debt, graded
S–F against par; par rises with level and is higher on easier
difficulties. `hint` is capped at three per game and costs 50
grade points each. `reset` before any ply keeps the setup and the
seed; mid-game it forfeits (100 grade debt carried into the next
game, level and difficulty ease, fresh seed). `next`/`reset` after
a finish starts the next game on a fresh seed: a win at or above
par raises the level and steps the difficulty up, a win below par
holds, and a loss or draw eases both. A game undecided after 200
plies is adjudicated on score (higher wins, equal draws).

The board renders as text: `o`/`O` are red men/kings, `x`/`X` are
black men/kings, a dot is an empty dark square.

The frame is data: `view`/`layout` render a `Screen` document, and
the shell paints it in whichever presentation mode the session
negotiated — alternate, primary (cursor moves, erase/rewrite), or
the low-write text mode from the #14861 harness slices. The game
never changes when the mode does.

Records are published as JSON with keys `choices` (legal tap-choice
square indices), `red`, `black`, difficulty and live-score fields,
`level`, `par`, `grade`, `grade_points`, `debt`, `hints`,
`forfeits`, `games`, `phase`, `plies`, `turn`, `board`
(64-character board string), `red_player`, `black_player`, and
`app_result` (`{app_id: "checkers", result_kind: "match", players,
outcome, summary}`), so `id world records` and
`id world mirror` show the game state and can replicate it
peer-to-peer. Snapshots are the whole model as one JSON object;
campaign fields are appended only when non-default, so a
default-campaign snapshot in ordinary play is byte-identical to the legacy form and
legacy snapshots restore exactly as before. `restore` bounds forged
fields to reachable values (campaign consistency, capture counts
against the pieces actually missing, a board the rules could
produce, a phase the board supports) and rejects an out-of-bounds
snapshot to a fresh game instead of trapping. `SetBoard` setup is
host-only; a participant cannot forge a board.

## Local replay

For a game driven entirely by recorded participant inputs, start with
the unsigned seed `18446744073709551615` (`18446744073709551615n` in
JavaScript). This preset requests no subscriptions and ignores host
events. Participant inputs claim seats under the usual turn rules.
Only local snapshots include `"local_only":1`. Restoring a local save
or starting another game in that session keeps the preset. All other
launch seeds and legacy saves retain the `players` subscription.

For a two-seat capture, participant 1 plays `a3b4`, participant 2
plays `d6c5`, then participant 1 jumps with `b4d6`. Without a host
roster, coordinate moves wait for the other participant.

## Two players

The world holds two seats, red and black. A participant's first
key takes the first open seat, red before black; with both seats
held, a third participant only watches. Turn order is enforced by the
world program, not the screen: keys from the side not to move, from a
watcher, or from the host change nothing, and a key that ends a turn
ends that player's input, so the rest of one event cannot move for the
opponent. An open seat is played by the weak AI, so one player alone
gets the single-player game above unchanged. When a seated player
leaves (a `players` presence event from the host), their seat opens,
the board says so, and the AI moves for that side at once if it was
their turn. The bottom row names who plays each side (`R:ann  B:AI`).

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

## Host ABI & Platform Contracts

`app.toml` declares `id = "checkers"`, `name = "Checkers"`, `version = "0.1.0"`,
`primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program] kind = "roc-world"`,
`source = "program/"`, `[interfaces.web]` with `mode = "adapter"` and `route = "/checkers"`,
`wasm_bundle = "web/checkers-web.wasm"`, and
`supported = ["roc-world", "roc-web-wasm", "roc-stdio",
"roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "screen"`, `line_mode = true`, `purity = "impure"`,
`permissions = ["players"]`).

- `game/Game.roc` implements the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `Game.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/checkers-web.wasm`): binds `Game.program`
  - `stdio/main.roc` (`roc-stdio`): local `{ init, update, view }` adapter wrapping `Game.program` (joins two synthetic players `Red` and `Black` in `init`)

## Build and test

From the repository root (remote CI is the supported verification path; all inline `expect` unit tests live in `game/Game.roc`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/checkers/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/checkers/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/checkers/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/checkers/stdio/build.sh
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/checkers.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: arrows/WASD, Enter to select and move
```

## Standalone browser WASM (`roc-web-wasm`)

All game logic lives in the platform-agnostic Roc package `game/` (`game/Game.roc`,
exporting the 8-field `program = { init, update, view, layout, records, wants, snapshot, restore }`
record with inline `expect` tests), shared across `program/main.roc` (`roc-world`
for `id` CLI/server), `web/main.roc` (`roc-web-wasm`, `web/checkers-web.wasm`), and
`stdio/main.roc` (`roc-stdio`, `stdio/build.sh`). With `line_mode = true`
(`default_surface = "screen"`, `purity = "impure"`, `permissions = ["players"]`),
`app.toml` also declares `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`,
and `roc-ssh`. The program conforms to the
[`roc-world` ABI](../../examples/roc-world/ABI.md) and
[WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).

```sh
# Unit tests and host builds from the repository root (remote CI is the supported verification path):
nix develop ./pkgs/id --command roc test pkgs/id/apps/checkers/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/checkers/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/checkers/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/checkers/stdio/build.sh
# Or stage just checkers (or omit args to build all packaged web apps):
bash pkgs/id/examples/roc-web-wasm/build-apps.sh checkers
```

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T15:17:43Z` (`2027-01-01T09:17:43-06:00`)
- **Base commit:** `52da781aba13df523821cee80aabba60da4c92a2`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T15:17:43Z|2027-01-01T09:17:43-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `game/Game.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "checkers"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/checkers"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "screen"`, `line_mode = true`, `wasm_bundle = "web/checkers-web.wasm"`, `purity = "impure"`, `permissions = ["players"]`.
- **Static source verification:** 113 inline `expect` declarations in `game/Game.roc`; `wants` at lines `1663-1664` matches `wants = |model|` returning `{"v":1,"subscribe":["players"],"requests":[]}` (or empty for local replay seed `18446744073709551615`). Not compiled by producer (`compiled_by_producer: false`).
