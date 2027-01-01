# Lexicon Ledger puzzle core

Pure zero-dependency Roc package ([`package.roc`](package.roc), `package [Ledger]`, module [`Ledger.roc`](Ledger.roc)) implementing a
four-glyph fictional language puzzle driven by journal observations. Map
four marks (`0..3`) one-to-one to the four lexicon meanings (`0..3`), clear
an entry to free its meaning for another glyph, and submit to verify a
complete assignment without revealing which individual entries were right.
This is an authored puzzle core, not a translation service, cryptographic
exercise, or hosted game.

An unassigned slot is represented by `4`. Invalid calls leave the caller's
prior state intact. Keep separate `State` values per `Edition` so guesses in
`Garden` and `Observatory` do not interfere.

## Public API (`Ledger`)

- **Types**:
  - `Edition` — `[Garden, Observatory]`.
  - `State` — `{ guesses : List(U8), solved : Bool }`.
  - `Checkpoint` — `{ edition : Edition, state : State }`.
  - `Entry` — `{ glyphs : List(U8), note : Str }`.
  - `Failure` — `[UnknownGlyph, UnknownMeaning, UsedMeaning, BadState, Finished, Incomplete, Wrong]`.
- `Ledger.meanings : List(Str)` — candidate words in index order `0..3`:
  `["seed", "sun", "water", "grow"]`.
- `Ledger.journal : List(Entry)` — legacy alias for
  `Ledger.journal_for(Edition.Garden)`.
- `Ledger.journal_for : Edition -> List(Entry)` — returns the four
  environmental observation entries for `Garden` or `Observatory`.
- `Ledger.start : {} -> State` — initializes `{ guesses: [4, 4, 4, 4], solved: Bool.False }`.
- `Ledger.assign : State, U64, U8 -> Try(State, Failure)` — assigns
  `meaning` (`0..3`) to `glyph` (`0..3`), returning `Finished`, `BadState`,
  `UnknownGlyph`, `UnknownMeaning`, or `UsedMeaning` if another glyph already
  holds that meaning.
- `Ledger.clear : State, U64 -> Try(State, Failure)` — resets `glyph` (`0..3`)
  to unassigned (`4`), returning `Finished`, `BadState`, or `UnknownGlyph`.
- `Ledger.submit : State -> Try(State, Failure)` — legacy alias for
  `Ledger.submit_for(Edition.Garden, state)`.
- `Ledger.submit_for : Edition, State -> Try(State, Failure)` — checks a
  complete assignment for `edition`, setting `solved: Bool.True` on match or
  returning `Finished`, `BadState`, `Incomplete`, or `Wrong` without per-mark
  hints.
- `Ledger.snapshot : Edition, State -> Try(Str, [Invalid])` — encodes one
  edition's state into a 12-byte local checkpoint token
  `LL1:<G|O>:<4 digits in 0..4>:<0|1>`. Rejects invalid/duplicated guesses
  and impossible `solved: True` states; an unsubmitted correct guess stays
  unconfirmed (`0`).
- `Ledger.restore : Str -> Try(Checkpoint, [Invalid])` — validates and
  decodes a 12-byte `LL1` token back into `{ edition, state }`, rejecting
  malformed tokens, duplicate guesses, or unconfirmed `solved` flags. Keep
  separate tokens per edition; tokens are for local practice and are not
  leaderboard proof.

## Testing

Run with the repository-pinned Roc compiler from the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-lexicon-ledger/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-lexicon-ledger/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-lexicon-ledger/tests/package.roc
```

- [`package.roc`](package.roc) exposes [`Ledger.roc`](Ledger.roc) (`0` inline `expect` assertions).
- [`tests/package.roc`](tests/package.roc) imports this package via the `ledger` alias (`package [Consumer] { ledger: "../package.roc" }`).
- [`tests/Consumer.roc`](tests/Consumer.roc) exercises the `Ledger` API with `34` `expect` assertions.
- Companion consumers: [lexicon-ledger-stdio](../../examples/lexicon-ledger-stdio/README.md) and [lexicon-ledger](../../apps/lexicon-ledger/README.md).

## Host ABI & Platform Contract

`id-lexicon-ledger` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Ledger]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC.
