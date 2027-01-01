# Daily Lexicon rules

`Daily.start(day)` creates a six-guess local daily puzzle. Use a nonnegative
UTC day index at the host boundary for consistent indexing. The small v1 board
rotates through 32 authored lowercase words. It is public and repeats; it is
not a blind challenge service or a large dictionary.

`Daily.solution(day)` returns the five-letter v1 answer for `day % 32`.
`Daily.grade(answer, guess)` awards exact matches first and only counts unused
occurrences for misplaced letters (`Mark`: `Exact`, `Present`, `Absent`).
`Daily.guess(state, word)` applies one guess and returns a `Turn`
(`{ state, marks, remaining }`) without consuming attempts on invalid inputs.
`Daily.replay(day, guesses)` rebuilds `State` (`{ day, attempts, status }` with
`Status`: `Playing`, `Won`, `Lost`) solely from the day and legal guesses,
rejecting extra turns after the result (`Failure`: `BadAnswer`, `BadGuess`,
`Finished`). The core allows any five lowercase ASCII letters; dictionary
membership, trivia, and public ranking are not included; the companion `roc-stdio` terminal host lives in [`../../examples/daily-lexicon-stdio/README.md`](../../examples/daily-lexicon-stdio/README.md).

## Public API (`Daily`)

Exported by [`package.roc`](package.roc) (`package [Daily] {}`) from [`Daily.roc`](Daily.roc):

- **Types**:
  - `Mark := [Exact, Present, Absent]`
  - `Status := [Playing, Won, Lost]`
  - `State := { day : U64, attempts : List(Str), status : Status }`
  - `Turn := { state : State, marks : List(Mark), remaining : U64 }`
  - `Failure := [BadAnswer, BadGuess, Finished]`
- **Functions**:
  - `solution : U64 -> Str` — returns the five-letter v1 answer for `day % 32`.
  - `start : U64 -> State` — initializes a fresh six-guess state for `day`.
  - `grade : Str, Str -> Try(List(Mark), Failure)` — grades `guess` against `answer`, rejecting invalid words with `BadAnswer` or `BadGuess`.
  - `guess : State, Str -> Try(Turn, Failure)` — applies one guess to an active state, returning `Err(Finished)` once won or lost.
  - `replay : U64, List(Str) -> Try(State, Failure)` — deterministically replays a full sequence of legal guesses from `start(day)`.

## Testing

Run with the repository-pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-daily-lexicon/tests/package.roc
```

The [package manifest](package.roc) has 0 inline `expect` checks, and the [consumer test manifest](tests/package.roc) (`lex: "../package.roc"`) exposes [`tests/Consumer.roc`](tests/Consumer.roc) (10 `expect`s).

## Host ABI & Platform Contract

[`package.roc`](package.roc) declares `package [Daily] {}` with zero host dependencies and zero runtime capability requirements (`purity = "pure"`, `permissions = []`). Downstream apps embedding `id-daily-lexicon` inherit no extra host surface or capability grants under [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), or the [`patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governance contract.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [`id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
