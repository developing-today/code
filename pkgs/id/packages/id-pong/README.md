# id-pong

Zero-dependency pure Roc two-player Pong arcade rules and text renderer for
`id`. The board spans `x = 0..8` and `y = 0..6` (up is `-y`), with paddle
centers clamped to `y = 1..5` covering `center +/- 1`. Each explicit tick moves
both paddles, resolves vertical wall reflection, and tests the approached
side's paddle without reading a host clock.

## Exports

- `Pong`
  - Types: `Move := [Up, Hold, Down]`, `Side := [Left, Right]`,
    `Result := [Playing, Won(Side)]`, `Tick := { left : Move, right : Move }`,
    `Ball := { x : I64, y : I64, vx : I64, vy : I64 }`,
    `State := { ball : Ball, left_center : I64, right_center : I64, left_score : U64, right_score : U64, result : Result, sequence : U64 }`,
    `Event := [Traveled, PaddleHit(Side), Point(Side)]`,
    `Receipt := { state : State, event : Event, ordinal : U64 }`,
    `Replay := { state : State, accepted : List(Receipt) }`,
    `Failure := [Finished]`,
    `ReplayFailure := { ordinal : U64, reason : Failure }`.
  - Values & functions: `initial`, `tick`, `replay`, `replay_bounded`.
- `PongText`
  - Types: `Failure := [BadShape, BadPaddle(Pong.Side), Refused(Pong.Failure)]`,
    `ResumeFailure := [TooManyTicks, SequenceExhausted, RejectedReplay(ReplayFailure)]`,
    `ReplayFailure := [TooManyTicks, Rejected({ ordinal : U64, reason : Failure })]`.
  - Functions: `parse` (accepts `"<left> <right>"` using lowercase `"up"`,
    `"hold"`, or `"down"` separated by a single ASCII space), `step`, `replay`,
    `resume_bounded`, `render`, `render_after`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-pong/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-pong/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-pong/tests/package.roc
```

- [package.roc](package.roc) exports `[Pong, PongText]` with zero package dependencies and `18` inline `expect` assertions (`9` in [Pong.roc](Pong.roc) and `9` in [PongText.roc](PongText.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `pong` alias (`package [Consumer, TextConsumer] { pong: "../package.roc" }`) and runs `8` consumer `expect` assertions (`4` in [tests/Consumer.roc](tests/Consumer.roc) and `4` in [tests/TextConsumer.roc](tests/TextConsumer.roc)) — `26` total across package and consumer tests.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`, daily `08:41 UTC` + `workflow_dispatch`)
- Roc game CI workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`, daily `07:17 UTC` + `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
