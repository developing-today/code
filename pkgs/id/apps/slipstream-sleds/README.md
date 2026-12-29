# Slipstream Sleds

Slipstream Sleds is a two-rider sled race played as a three-heat campaign.
Each round records one choice for each rider, then resolves both choices
together. First to the finish wins the heat: heat 1 is 12 m, heat 2 is
16 m, and heat 3 is 20 m. Winning banks P1's heat score and advances to
the next heat against a smarter CPU; losing, tying, or quitting retries
the heat against an eased CPU at a priced attempt with the banked
score kept, and winning heat 3 takes the champion
banner. Riders crossing the line in the same round tie, even if their
distances differ. Sleds never occupy or block one another, so a boost can
pass a trailing sled without contact. The board always shows GOAL,
DANGER (whether the CPU can finish next round), SCORE, and GRADE lines;
a clean win grades S, priced costs step the grade down, a tie is D at
best, and a loss or quit is F.

Moves are never dead copies of each other:

- `coast` moves 1 m.
- `draft` depends on position: trailing it moves 1 m and earns 1 heat
  (cap 3); tied on a straight it tucks in and stalls at 0 m to fall
  behind and earn heat next; tied in a turn (every fourth round) it
  corners for 1 m and 1 heat; leading it surges 2 m by burning 1 heat
  (with no heat and no slipstream ahead, it matches coast).
- `boost` spends 2 heat on any round: 3 m in a turn, 2 m on a straight,
  so firing early and saving for the turn are both real options. The
  board always states whether boost is ready or locked and what draft
  would do from the current positions.

Scoring is arcade-style and derived from the round journal: heat earned
10, boost 25 in a turn / 15 on a straight, leading surge 15, a clean
pass 30, leading out of a turn 15, and a finish payout of 100 plus 10
per metre of margin plus a speed bonus, or 40 each for a tie.

The solo CPU boosts in turns when it has heat and drafts while trailing.
In heat 2 it also setup-drafts from a tie, corners for heat, and
straight-boosts to steal a photo finish; in heat 3 it also boosts on
straights to close a gap. Winning escalates (longer track, smarter CPU,
fewer hints); losing, tying, or quitting retries the heat against a CPU
eased one tier, priced by an attempt counter that docks the banked
score and grade, so a retry is never the identical heat for free.

The pure rules live in `game/Game.roc`. The `program/`, `web/`, and `stdio/`
entrypoints import that same module for `roc-world`, `roc-web-wasm`, and
`roc-stdio`. This slice is solo-versus-CPU plus hotseat; it has no online
matchmaking or protected remote seats.

## Play

The board declares its button row for the default-controls deck. Every
label is exactly a lowercase command token that is live in the current
state — a locked `boost`, spent `hint`, `next` mid-heat, and other dead
controls are omitted (the opening row is):

```text
Buttons: [coast] [draft] [hint] [quit]
```

Tap a button, press its key, or type the same command in the text box /
terminal — all three take the same path (bracketed and capitalised forms
also fire). Solo text commands are `coast`, `draft`, and `boost` (or
`1`/`2`/`3`) against the CPU, resolving a full round at once. `hint`
names a strong move, capped per heat (3/2/1 by heat); each hint adds
priced debt (cap 9) that docks the effective score and grade and
survives `reset`, `quit`, `next`, and restore. `quit` forfeits the heat
at grade F. `next` (aliases `rematch`, `retry`, `restart`) is live only
once a heat is finished: it banks a win and advances, or retries the
heat after a loss, tie, or quit at a raised attempt. `reset` starts a
fresh campaign once there is progress to wipe, keeping the hint debt
and raising the attempt. Junk or inapplicable input is a loud `ERROR`
with no game-state change. For hotseat, enter
`p1 coast`/`p1 draft`/`p1 boost` (or `a`/`s`/`d`) and the matching `p2`
commands (or `j`/`k`/`l`); the game waits for both inputs before it
changes either rider, so input arrival order does not decide the
outcome, and the board shows only waiting/ready, never the locked-in
choice. The touch controls wrap at 360 px.

The versioned snapshot is an ASCII save: an eleven-byte `S2` header
(`S2`, the heat digit, six banked-score digits, and two pending-choice
digits) plus two choice digits per resolved round — at most 80 rounds
in the slowest heat-3 race. `S3` is additive: the same header plus five
priced-state digits (hint debt, hints used, attempt, forfeit flag, note
code), emitted only when any of them is nonzero, so fresh and debt-free
snapshots stay byte-identical to `S2`. The journal stores resolved
action pairs; replay starts from the heat's fixed grid and re-applies
those pairs, re-deriving distances, heat, and scores, and falls back to
`init(0)` on malformed or forged snapshots (header digits are
bounds-checked before use). Legacy `S1` snapshots (heat 1, no banked
score) and `S2` snapshots still restore. `records` publishes the
current result as JSON with heat, finish, distances, scores, banked and
effective score, hints, debt, attempt, forfeit flag, grade, and an
`app_result` record. Roc expects (`99` in `game/Game.roc`) cover
simultaneous input order, drafting, surging, straight and turn boosting,
finish ties, a full solo heat played to a win and to a loss, the whole
three-heat campaign to the champion banner, CPU escalation and retry
easing, verbatim state-aware buttons, junk-input ERRORs with zero
change, priced hint debt surviving reset/quit/next/restore, quit
forfeits, reset/retry pricing, replay, legacy snapshots, forged
snapshot rejection, and snapshot bounds.

## Platforms and capabilities

Declared in `app.toml`:

- Identity & genres: `id = "slipstream-sleds"`, `name = "Slipstream Sleds"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`
- Program: `[program]` (`kind = "roc-world"`, `source = "program/"`)
- Route: `/slipstream-sleds` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/slipstream-sleds-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Build and test

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/slipstream-sleds/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/slipstream-sleds/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slipstream-sleds/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/slipstream-sleds/stdio/build.sh
```

The nightly/manual `id roc game` workflow runs these checks; the commands
above exercise all three advertised entrypoints.

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program`; `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) wraps `Game.program` with `Inspect.stdio(Game.program)` from `id-midway-kit`.
- **Capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `game/Game.roc:558-559` (`wants = |_m| "{}"`).
- **Build scripts & outputs:** `program/build.sh` (`program/slipstream-sleds.wasm`), `web/build.sh` (`web/slipstream-sleds-web.wasm`, checked via `wasm_size_budget slipstream-sleds slipstream-sleds-web.wasm`), and `stdio/build.sh` (delegating to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh)) enforce a zero-argument interface and exit with status `2` on unexpected arguments.
