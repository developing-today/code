# id-pig

Zero-dependency pure Roc two-player Pig dice game rules and text/audit renderer
for `id`. Uses explicit reproducible non-cryptographic rolls (`seed` in
`1..2147483646`). On a turn, rolling `1` busts and passes the turn; banking a
positive `held` total passes the turn or wins at 100 points.

## Exports

Exported by [`package.roc`](package.roc) (`package [Pig, PigText] {}`):

- `Pig` ([`Pig.roc`](Pig.roc))
  - Types: `Player := [First, Second]`, `Action := [Roll(Player), Bank(Player)]`,
    `Outcome := [InPlay, Won(Player)]`, `Result := [NoRoll, Rolled(U64)]`,
    `State := { rng : U64, turn : Player, first_score : U64, second_score : U64, held : U64, outcome : Outcome, sequence : U64 }`,
    `Accepted := { state : State, ordinal : U64, action : Action, result : Result }`,
    `Replay := { state : State, accepted : List(Accepted) }`,
    `Failure := [InvalidSeed, WrongPlayer, EmptyBank, Finished]`,
    `ReplayFailure := [BadSeed, Rejected({ ordinal : U64, reason : Failure })]`.
  - Functions: `start`, `apply`, `replay`, `replay_bounded`.
- `PigText` ([`PigText.roc`](PigText.roc))
  - Types: `Failure := [UnknownCommand, Refused(Pig.Failure)]`,
    `Evidence := [Rolled({ player : Pig.Player, face : U64 }), Banked({ player : Pig.Player, points : U64 })]`,
    `Entry := { core : Pig.Accepted, evidence : Evidence }`,
    `Replay := { state : Pig.State, accepted : List(Entry) }`,
    `ReplayFailure := [TooManyCommands, BadStart(Pig.Failure), Rejected({ ordinal : U64, reason : Failure })]`.
  - Functions: `step` (accepts exact lowercase `"roll"` or `"bank"`), `replay`,
    `render`, `audit_line`, `render_audit`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-pig/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-pig/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-pig/tests/package.roc
```

The [package manifest](package.roc) includes 17 inline `expect` checks (10 in [`Pig.roc`](Pig.roc) and 7 in [`PigText.roc`](PigText.roc)), and the [consumer suite](tests/package.roc) (`pig: "../package.roc"`) exposes 2 test modules totaling 6 `expect`s (23 total): [`tests/Consumer.roc`](tests/Consumer.roc) (5 `expect`s) and [`tests/TextConsumer.roc`](tests/TextConsumer.roc) (1 `expect`).

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [Pig, PigText] {}` with zero external package dependencies, zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14 `web_*` exports + linear `memory`, `web_abi_version() -> 1`), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — `id roc game`, scheduled daily at `07:17 UTC` (`17 7 * * *`), plus `workflow_dispatch` (`5`–`180` minute per-job timeouts).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — `id`, scheduled daily at `08:41 UTC` (`41 8 * * *`), plus `workflow_dispatch` (`5`–`60` minute per-job timeouts).
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
