# id-mastermind

Zero-dependency pure Roc Mastermind code-breaking game rules for `id` with an
explicit guesser projection (`View`). The trusted host must keep `State` and
the secret `answer` private; this package is a pure rules model, not an
authorization boundary.

## Exports

- `Mastermind`
  - Types:
    - `Status := [Playing, Won, Lost]`
    - `Feedback := { exact : U64, misplaced : U64 }`
    - `Guess := { pegs : List(U64), feedback : Feedback }`
    - `State := { answer : List(U64), guesses : List(Guess), status : Status }`
    - `View := { history : List(Guess), remaining : U64, status : Status }`
    - `Failure := [BadSecret, BadGuess, Finished, RevealTooEarly]`
    - `ReplayFailure := [InvalidStart, Rejected({ ordinal : U64, reason : Failure })]`
  - Functions: `start`, `guess`, `guess_text`, `observe`, `suggest`,
    `suggest_bounded`, `show`, `reveal`, `replay`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-mastermind/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-mastermind/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-mastermind/tests/package.roc
```

- [package.roc](package.roc) exports `[Mastermind]` with zero package dependencies and `9` inline `expect` assertions in [Mastermind.roc](Mastermind.roc).
- [tests/package.roc](tests/package.roc) imports this package via the `puzzle` alias (`package [Consumer] { puzzle: "../package.roc" }`).
- [tests/Consumer.roc](tests/Consumer.roc) covers the exported API with `5` `expect` assertions (`14` total across package and consumer tests).
- Companion consumer app: [mastermind](../../apps/mastermind/README.md).

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC.
