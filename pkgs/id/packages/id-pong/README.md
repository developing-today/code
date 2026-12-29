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

```sh
cd pkgs/id/packages/id-pong
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) exposes 2 test modules (`Consumer` and `TextConsumer`).
## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
