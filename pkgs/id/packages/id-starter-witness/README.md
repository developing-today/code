# ID starter public API witnesses

One standalone importing Roc package compiles the existing public interfaces together. The thirteen named predicates in `Witness.roc` check the basic and programmer calculators, exact temperature and a typed refusal, Go's text scoring handoff, Reversi marks/score, seeded Snake, terminal Pong, the five-dice scorecard, folded UTF-8 iCalendar roundtrip, Pig audit and terminal refusal, and a two-brick Brick Breaker finish. They use emitted values and views, not source inspection or duplicated game algorithms.

## Remote-only verification

Push the commit and use the existing `developing-today/fleet` **fleet-command.yml** GitHub Actions workflow, with target repo `developing-today/code`, the full pushed SHA as `ref`, a unique dispatch ID and `runner=github`. In that job checkout, use the repository-pinned Roc toolchain (the version and artifact for the target ref, not a floating installation) to run:

```sh
roc test pkgs/id/packages/id-starter-witness/tests/package.roc
```

Accept only an exact target SHA in the job log, exit zero, and actual witness execution (thirteen consumer `expect` predicates; the witness and dependencies add more). A checkout, compiler version, or an empty test pass is not evidence. Do not run this on a laptop, sandbox or paid runner. No workflow, app registration, runtime, catalogue or deployment changes are part of this witness.

## Package export boundary and dependency list

- **Exposed package module (`package.roc`)**: `package [Witness] { ... }` mounting 11 sibling packages: `calc` (`../id-calculator/package.roc`), `bits` (`../id-programmer-calculator/package.roc`), `units` (`../id-unit-converter/package.roc`), `go` (`../id-go9/package.roc`), `reversi` (`../id-reversi/package.roc`), `snake` (`../id-snake/package.roc`), `pong` (`../id-pong/package.roc`), `dice` (`../id-dice-scorecard/package.roc`), `cal` (`../id-calendar-recurrence/package.roc`), `pig` (`../id-pig/package.roc`), and `brick` (`../id-brick-breaker/package.roc`).
- **Static `expect` inventory (13 local)**: [`Witness.roc`](Witness.roc) (`13` local `expect` predicates); [dedicated consumer](tests/Consumer.roc) imports the public module and exercises positive and negative cases for all thirteen predicates. The conformance recorder can require its dedicated result; see [CONFORMANCE.md](../CONFORMANCE.md).

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
