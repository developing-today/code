# Dragon Inn restoration

Pure zero-dependency Roc package (`package [Inn]`) implementing a
deterministic daily-turn loop for rebuilding a fictional inn. Use the three
turns in each day to forage supplies, brew a batch for coins, repair the inn,
or host a story night. Repairs spend wood and earn coins and renown; story
nights cost coins and build renown; each is allowed at most once per day. At
four renown the cellar opens for supply orders.

Advance days manually once all daily turns are spent. Rollover preserves
supplies, coins, and renown while resetting the once-per-day flags. Refused
actions cost nothing. Resource counters and renown saturate at `999` during
daily actions, and the calendar ends on day `366`. There is no real-time
clock, online economy, host, or deployment.

## Public API (`Inn`)

- **Types**:
  - `State` — `{ day, turns, coins, wood, herbs, renown, repaired, story_done }`.
  - `Action` — `[Forage, Batch, Repair, Story]`.
  - `Order` — `[Provisions, Preserves, Crates]`.
  - `OrderQuote` — `{ wood, herbs, coins }`.
  - `Failure` — `[BadState, NoTurns, NeedWood, NeedHerbs, NeedCoins, AlreadyToday, TurnsRemain, FinalDay]`.
  - `OrderFailure` — `[BadState, CellarLocked, NoTurns, NotEnoughStock, CoinLimit]`.
- `Inn.start : {} -> State` — initializes day `1` with `turns: 3`, `coins: 3`,
  `wood: 0`, `herbs: 0`, `renown: 0`, `repaired: Bool.False`, and
  `story_done: Bool.False`.
- `Inn.act : State, Action -> Try(State, Failure)` — spends one turn on a
  daily action (counters saturate at `999`):
  - `Forage`: `+2` wood, `+1` herbs.
  - `Batch`: requires `herbs >= 1`; `-1` herbs, `+4` coins.
  - `Repair`: once per day (`AlreadyToday`), requires `wood >= 2` (`NeedWood`);
    `-2` wood, `+3` coins, `+2` renown, sets `repaired`.
  - `Story`: once per day (`AlreadyToday`), requires `coins >= 2` (`NeedCoins`);
    `-2` coins, `+1` renown, sets `story_done`.
- `Inn.tomorrow : State -> Try(State, Failure)` — advances to `day + 1` with
  `turns: 3` and both daily flags cleared. Fails with `BadState`,
  `TurnsRemain` (if `turns > 0`), or `FinalDay` (on day `366`).
- `Inn.cellar_open : State -> Bool` — returns `True` when the state is valid
  and `renown >= 4`.
- `Inn.quote_order : Order -> OrderQuote` — returns the fixed stock cost and
  coin payout for a cellar commission:
  - `Provisions`: `2` wood, `1` herbs -> `7` coins.
  - `Preserves`: `0` wood, `2` herbs -> `9` coins.
  - `Crates`: `3` wood, `0` herbs -> `6` coins.
- `Inn.dispatch_order : State, Order -> Try(State, OrderFailure)` — spends one
  turn and the quoted stock to collect the coin payout once `cellar_open` is
  true. Refuses the entire order without charging stock on `BadState`,
  `CellarLocked`, `NoTurns`, `NotEnoughStock`, or `CoinLimit` (if
  `coins + quote.coins > 999`). Orders do not spend renown or alter
  `repaired`/`story_done`.
- `Inn.snapshot : State -> Try(Str, [Invalid])` — encodes a valid, portable
  state into `DI1:<day>:<turns>:<coins>:<wood>:<herbs>:<renown>:<flag>`, where
  `flag` packs `repaired` (`1`) and `story_done` (`2`) into `0..3`.
- `Inn.restore : Str -> Try(State, [Invalid])` — decodes a `DI1` token (at
  most 30 UTF-8 bytes, canonical 1–3 digit decimal fields, `flag <= 3`).
  Rejects noncanonical fields and incompatible turn/renown/flag combinations;
  it does not attest to the original action history, and a restored day does
  not grant new turns until normal `Inn.tomorrow` rollover.
