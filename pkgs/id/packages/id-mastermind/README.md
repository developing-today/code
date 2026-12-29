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

```sh
cd pkgs/id/packages/id-mastermind
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) exposes `Consumer`.
