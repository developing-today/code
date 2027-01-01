# id-brick-breaker

Zero-dependency pure Roc brick-breaker arcade rules and text renderer for `id`.
The arena is a rectangular integer grid (`x = 0..8`, `y = 0..6`), with brick
cells in rows `0..2` and the paddle on row `6`. Each tick moves the paddle,
resolves side/top wall reflections, and tests the resulting cell against bricks
or the paddle without consulting a host clock.

## Exports

- `Breaker`
  - Types: `Position := { x : I64, y : I64 }`, `Move := [Left, Hold, Right]`,
    `Status := [Playing, Won, Lost]`,
    `Event := [Traveled, Brick(Position), PaddleHit, Missed]`,
    `Ball := { x : I64, y : I64, vx : I64, vy : I64 }`,
    `State := { ball : Ball, center : I64, bricks : List(Position), points : U64, lives : U64, status : Status, sequence : U64 }`,
    `Tick := { state : State, event : Event, ordinal : U64 }`,
    `Replay := { state : State, accepted : List(Tick) }`,
    `Failure := [EmptyLayout, MalformedLayout, DuplicateBrick, InvalidLives, Finished]`,
    `ReplayFailure := [BadStart(Failure), Rejected({ ordinal : U64, reason : Failure })]`.
  - Functions: `start`, `tick`, `replay`, `resume`, `resume_bounded`.
- `BreakerText`
  - Types: `Failure := [UnknownCommand, Refused(Breaker.Failure)]`,
    `ResumeFailure := [TooManyCommands, SequenceExhausted, RejectedReplay(ReplayFailure)]`,
    `ReplayFailure := [TooManyCommands, BadStart(Breaker.Failure), Rejected({ ordinal : U64, reason : Failure })]`.
  - Functions: `parse` (accepts lowercase `"left"`, `"hold"`, or `"right"`),
    `step`, `replay`, `resume_bounded`, `render`, `render_after`.

## Testing

```sh
cd pkgs/id/packages/id-brick-breaker
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) exposes `Consumer` and `TextConsumer`.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
