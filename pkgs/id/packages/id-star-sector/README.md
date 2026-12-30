# Star Sector trade rules

Pure zero-dependency Roc package (`package [Sector]`) implementing
deterministic ship trading between three fictional ports (`Hub`, `Mine`,
`Garden`). Start at `Hub` with `30` credits and `8` fuel, manage a shared
`6`-unit cargo hold and `9`-unit fuel tank, and return to `Hub` with at least
`80` credits to complete the starter milestone.

Refused transactions leave the prior ship untouched. Credits cap at
`1,000,000`. This scenario has no moving market, network host, or live
deployments.

## Port Tables

| Port     | `Ore` (buy / sell) | `Food` (buy / sell) | Fuel price |
| -------- | ------------------ | ------------------- | ---------- |
| `Hub`    | `6` / `5`          | `7` / `6`           | `1`        |
| `Mine`   | `3` / `2`          | `9` / `8`           | `3`        |
| `Garden` | `10` / `8`         | `2` / `1`           | `2`        |

Travel fuel costs (`Sector.distance`): `0` to the same port, `3` between
`Mine` and `Garden`, and `2` for any leg involving `Hub`.

## Public API (`Sector`)

- **Types**:
  - `Port` — `[Hub, Mine, Garden]`.
  - `Goods` — `[Ore, Food]`.
  - `State` — `{ port, credits, fuel, ore, food }`.
  - `Action` — `[Jump(Port), Purchase({ goods, units }), Offload({ goods, units }), Refill(U64)]`.
  - `Voyage` — `{ state, completed }`.
  - `Ledger` — `{ voyage, moves, jumps, purchases, sales, fuel_bought, fuel_burned, goods_spent, goods_earned, fuel_spent }`.
  - `Quote` — `{ buy, sell }`.
  - `Margin` — `[Profit(U64), Loss(U64), Even]`.
  - `Preview` — `{ arriving, after_sale, spent, earned, fuel_used, replacement_cost, margin }`.
  - `Opportunity` — `{ destination, goods, units, profit, plan }`.
  - `Failure` — `[BadState, BadQuantity, SamePort, LowFuel, LowCredits, HoldFull, NotAboard, TankFull, CreditLimit]`.
  - `ReplayFailure` — `[Rejected({ index, cause }), TooLong]`.
- `Sector.start : {} -> State` — initializes `{ port: Hub, credits: 30, fuel: 8, ore: 0, food: 0 }`.
- `Sector.quote : Port, Goods -> Quote` — returns the fixed `{ buy, sell }`
  prices at `port`.
- `Sector.distance : Port, Port -> U64` — returns the fuel distance between
  two ports (`0`, `2`, or `3`).
- `Sector.fuel_price : Port -> U64` — returns per-unit fuel price at `port`.
- `Sector.travel : State, Port -> Try(State, Failure)` — jumps to `dest`,
  deducting fuel or refusing with `BadState`, `SamePort`, or `LowFuel`.
- `Sector.buy : State, Goods, U64 -> Try(State, Failure)` — buys `1..6` units
  into the shared 6-unit hold (`BadState`, `BadQuantity`, `HoldFull`,
  `LowCredits`).
- `Sector.sell : State, Goods, U64 -> Try(State, Failure)` — sells `1..6`
  units aboard (`BadState`, `BadQuantity`, `NotAboard`, `CreditLimit` above
  `1,000,000`).
- `Sector.refuel : State, U64 -> Try(State, Failure)` — buys `1..9` fuel up
  to tank capacity `9` (`BadState`, `BadQuantity`, `TankFull`, `LowCredits`).
- `Sector.preview : State, Port, Goods, U64 -> Try(Preview, Failure)` —
  simulates `buy`, `travel`, and `sell` on a copy of the ship without
  mutating input. `margin` deducts advisory `replacement_cost`
  (`fuel_used * fuel_price(state.port)`) while `after_sale` has not bought
  replacement fuel.
- `Sector.opportunities : State -> Try(List(Opportunity), Failure)` — returns
  one best positive-margin plan per reachable destination/commodity pair in
  `Hub`, `Mine`, `Garden` order (`Ore` before `Food`), preferring fewer units
  on profit ties and omitting break-even or losing trades.
- `Sector.milestone : State -> Bool` — returns `True` when `state` is valid,
  at `Hub`, and `credits >= 80`.
- `Sector.replay : List(Action) -> Try(Voyage, ReplayFailure)` — replays up
  to `256` accepted actions from `start({})`, keeping `completed: True` once
  the milestone is reached even if later spending drops credits. Reports
  `TooLong` above 256 actions or `Rejected` with a zero-based `index`.
- `Sector.replay_ledger : List(Action) -> Try(Ledger, ReplayFailure)` — runs
  the same verified replay as `Sector.replay` and returns full move, jump,
  purchase, sale, fuel, and credit accounting with no partial ledger on
  rejection. This is local replay arithmetic, not proof of live play.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-star-sector/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-star-sector/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-star-sector/tests/package.roc
```

- [package.roc](package.roc) exports `[Sector]` with zero package dependencies (`0` inline `expect` assertions in [`Sector.roc`](Sector.roc)).
- [tests/package.roc](tests/package.roc) imports this package via the `sector` alias (`package [Consumer, OpportunityConsumer, LedgerConsumer] { sector: "../package.roc" }`).
- Consumer test modules (49 `expect` assertions total):
  - [tests/Consumer.roc](tests/Consumer.roc) — 40 `expect` assertions.
  - [tests/OpportunityConsumer.roc](tests/OpportunityConsumer.roc) — 5 `expect` assertions.
  - [tests/LedgerConsumer.roc](tests/LedgerConsumer.roc) — 4 `expect` assertions.
- Companion consumer example: [star-sector-stdio](../../examples/star-sector-stdio/README.md).

## Scheduled CI & Fleet Registry

Package checks and game-suite schedules are tracked in [doc/fleet-schedule-registry.md](../../../../doc/fleet-schedule-registry.md):

- [.github/workflows/id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` UTC, plus `workflow_dispatch`.
- [.github/workflows/id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` UTC, plus `workflow_dispatch`.
- [doc/living/patch-series-exchange.md](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
