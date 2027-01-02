# Five-dice scorecard

This pure Roc package (`package [Scorecard, Turns, TurnsText]`) provides a
seeded, non-monetary five-dice game. `Scorecard` manages categories and
totals. `Turns` handles typed rolls, holds, and replay. `TurnsText` parses
text commands, replays capped tapes, and renders a text view. Hosts can use
the typed API for touch controls without copying the rules.

From `pkgs/id`, find the public checkpoint helper and run the external
package consumer using the pinned Roc compiler:

```sh
python3 -B scripts/roc-kit.py list --all --package id-dice-scorecard TurnsText.resume_bounded
nix develop . --command roc test packages/id-dice-scorecard/tests/package.roc
```

## Public API

### `Scorecard`

- **Types**: `Category` (`Ones`, `Twos`, `Threes`, `Fours`, `Fives`, `Sixes`,
  `ThreeKind`, `FourKind`, `FullHouse`, `SmallStraight`, `LargeStraight`,
  `FiveAlike`, `Chance`), `Slot` (`{ category, points }`), `State`
  (`{ used : List(Slot) }`), `Totals` (`{ upper, lower, bonus, total, complete }`),
  `ScorePreview` (`{ slot, resulting, bonus_added }`), and
  `Failure` (`[InvalidHand, CategoryUsed]`).
- `Scorecard.empty : State` — returns an empty scorecard (`{ used: [] }`).
- `Scorecard.score : Category, List(U64) -> Try(U64, Failure)` — computes the
  score for a valid five-die hand (`1..6`) in `category`, returning
  `Failure.InvalidHand` otherwise.
- `Scorecard.available : State, List(U64) -> Try(List(Slot), Failure)` —
  previews all unused categories in card order without filling a slot; legal
  zero-point choices remain visible.
- `Scorecard.preview_totals : State, List(U64) -> Try(List(ScorePreview), Failure)` —
  shows each legal choice's resulting `Totals` and any newly earned
  `bonus_added` without modifying the input card or ranking future turns.
- `Scorecard.best_immediate : State, List(U64) -> Try([NoOpenSlot, Best(Slot)], Failure)` —
  picks the highest immediate score, breaking ties by card order (does not
  account for future turns or upper-section bonus pacing).
- `Scorecard.record : State, Category, List(U64) -> Try(State, Failure)` —
  records a category (including zero-point scores), returning
  `Failure.CategoryUsed` if already filled.
- `Scorecard.totals : State -> Totals` — sums upper (`Ones..Sixes`) and lower
  categories, adds a `35`-point upper bonus when `upper >= 63`, and sets
  `complete` when all 13 slots are filled.

### `Turns`

- **Types**: `Action` (`[Roll(List(U64)), Score(Scorecard.Category)]`),
  `State` (`{ rng, dice, rolls, sequence, card }`), `Receipt`
  (`{ ordinal, action, state }`), `Replay` (`{ state, accepted }`), `Failure`
  (`[InvalidSeed, FirstRollCannotHold, InvalidHold, RollLimit, NoRoll, ScoreRefused(Scorecard.Failure), Completed]`),
  and `ReplayFailure` (`[BadSeed, Rejected({ ordinal, reason })]`).
- `Turns.start : U64 -> Try(State, Failure)` — starts a session from an
  explicit non-cryptographic seed in `1..2147483646` (otherwise
  `Failure.InvalidSeed`).
- `Turns.apply : State, Action -> Try(Receipt, Failure)` — advances a state
  from `start`/`apply`/`replay`. Each turn allows up to 3 rolls; `Roll(held)`
  takes distinct zero-based die positions (`0..4`), cannot hold on the first
  roll, and consumes one roll even if all five dice are held. `Score` requires
  at least one roll in the current turn.
- `Turns.replay : U64, List(Action) -> Try(Replay, ReplayFailure)` — replays
  typed actions from `seed`, reporting `BadSeed` or the first rejected
  action's 1-based `ordinal` and `reason`.

### `TurnsText`

- **Types**: `InputFailure` (`[BadCommand, BadHold, BadCategory]`),
  `Failure` (`[Input(InputFailure), Refused(Turns.Failure)]`), `ReplayFailure`
  (`[BadSeed, TooManyCommands, Rejected({ ordinal, reason })]`),
  `CompletedScore` (`{ totals : Scorecard.Totals, accepted_commands : U64 }`),
  `CompletedFailure` (`[ReplayRejected(ReplayFailure), Incomplete({ accepted_commands, open_categories })]`),
  and `ResumeFailure` (`[TooManyCommands, SequenceExhausted, RejectedReplay(ReplayFailure)]`).
- `TurnsText.parse : Str -> Try(Turns.Action, InputFailure)` — parses a
  lowercase ASCII command (at most 32 UTF-8 bytes, single spaces): `roll`,
  `roll 1 3` (distinct one-based hold positions `1..5`), or `score <category>`
  using `ones`, `twos`, `threes`, `fours`, `fives`, `sixes`, `three-kind`,
  `four-kind`, `full-house`, `small-straight`, `large-straight`, `five-alike`,
  or `chance`.
- `TurnsText.apply : Turns.State, Str -> Try(Turns.Receipt, Failure)` — parses
  and applies one text command.
- `TurnsText.replay : U64, List(Str) -> Try(Turns.Replay, ReplayFailure)` —
  replays up to 64 commands from `seed` (a complete game takes at most 52
  accepted actions), returning `TooManyCommands` above 64 or the 1-based
  ordinal of the first malformed or refused command.
- `TurnsText.completed_score : U64, List(Str) -> Try(CompletedScore, CompletedFailure)` —
  recomputes totals for a finished game from `seed` and a capped tape,
  rejecting invalid commands (`ReplayRejected`) and unfinished games
  (`Incomplete`). It does not take a claimed score and cannot verify the
  player's identity, which rules release was used, or whether the run happened
  live.
- `TurnsText.resume_bounded : Turns.State, List(Str), U64 -> Try(Turns.Replay, ResumeFailure)` —
  continues a trusted checkpoint under both the caller's `limit` and the hard
  64-command chunk cap, guarding against `U64` sequence overflow
  (`SequenceExhausted`).
- `TurnsText.render : Turns.State -> Str` — renders current dice (`-` when
  unrolled), rolls remaining, `Playing`/`Complete` status, all 13 category
  slots (`-` for unused, `0` for a recorded zero), and totals.

## Reopen a game without redrawing dice

The [consumer manifest](tests/package.roc) aliases the package as `dice`.
Import `dice.TurnsText` in the same way. A host can replay a trusted
prefix, persist the returned state, then apply a bounded suffix:

```roc
prefix = TurnsText.replay(1, ["roll", "roll 2 4"]) ?? crash "valid prefix"
resumed = TurnsText.resume_bounded(prefix.state, ["score chance", "roll"], 2)
```

The [consumer test](tests/Consumer.roc) compares the result with the same four
commands played uninterrupted: the render and seeded position agree, and the
suffix receipts retain absolute ordinals 3 and 4. Text holds are one-based;
typed holds are zero-based. Both the caller limit and the hard 64-command
chunk limit apply. A refused suffix returns no replacement state, including
when earlier actions within that suffix were valid.

Keep storage and optional score sharing in the host. The checkpoint helper
expects state produced by the rules, not an arbitrary serialized world from a
remote player. To check a claimed score from an untrusted host, start from a
trusted seed and replay the allowed command history; this package does not
establish identity, host trust, or a leaderboard publication policy.

## Testing

Run both the package and consumer test suites from the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-dice-scorecard/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-dice-scorecard/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-dice-scorecard/tests/package.roc
```

- [package.roc](package.roc) exports `[Scorecard, Turns, TurnsText]` with 45 inline `expect` assertions (`25` in [Scorecard.roc](Scorecard.roc), `11` in [Turns.roc](Turns.roc), and `9` in [TurnsText.roc](TurnsText.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `dice` alias and runs [tests/Consumer.roc](tests/Consumer.roc) (`15` `expect` assertions; `60` total across package and consumer tests).

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [Scorecard, Turns, TurnsText] {}` with zero external package dependencies, zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1: `16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1: `14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), or native `x64musl` and `arm64musl` 3-callback stdio apps targeting [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`roc_init`, `roc_update`, `roc_view`; see [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — `id`, daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series exchange contract.
