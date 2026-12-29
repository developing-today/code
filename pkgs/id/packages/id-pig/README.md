# id-pig

Zero-dependency pure Roc two-player Pig dice game rules and text/audit renderer
for `id`. Uses explicit reproducible non-cryptographic rolls (`seed` in
`1..2147483646`). On a turn, rolling `1` busts and passes the turn; banking a
positive `held` total passes the turn or wins at 100 points.

## Exports

- `Pig`
  - Types: `Player := [First, Second]`, `Action := [Roll(Player), Bank(Player)]`,
    `Outcome := [InPlay, Won(Player)]`, `Result := [NoRoll, Rolled(U64)]`,
    `State := { rng : U64, turn : Player, first_score : U64, second_score : U64, held : U64, outcome : Outcome, sequence : U64 }`,
    `Accepted := { state : State, ordinal : U64, action : Action, result : Result }`,
    `Replay := { state : State, accepted : List(Accepted) }`,
    `Failure := [InvalidSeed, WrongPlayer, EmptyBank, Finished]`,
    `ReplayFailure := [BadSeed, Rejected({ ordinal : U64, reason : Failure })]`.
  - Functions: `start`, `apply`, `replay`, `replay_bounded`.
- `PigText`
  - Types: `Failure := [UnknownCommand, Refused(Pig.Failure)]`,
    `Evidence := [Rolled({ player : Pig.Player, face : U64 }), Banked({ player : Pig.Player, points : U64 })]`,
    `Entry := { core : Pig.Accepted, evidence : Evidence }`,
    `Replay := { state : Pig.State, accepted : List(Entry) }`,
    `ReplayFailure := [TooManyCommands, BadStart(Pig.Failure), Rejected({ ordinal : U64, reason : Failure })]`.
  - Functions: `step` (accepts exact lowercase `"roll"` or `"bank"`), `replay`,
    `render`, `audit_line`, `render_audit`.

## Testing

```sh
cd pkgs/id/packages/id-pig
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) exposes 2 test modules (`Consumer` and `TextConsumer`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
