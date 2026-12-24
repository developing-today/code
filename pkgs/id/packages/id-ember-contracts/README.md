# Ember Engine workshop orders

This pure package advances a workshop through lanterns, a water pump,
and an observatory. Pass stored ingots to fulfill the currently offered
order. A successful receipt returns the exact ingots used, remaining
stock, new progress, and merit awarded. Lifetime merit is derived from
progress. A repeat, out-of-order request, or shortfall changes nothing.

The package does not alter the Ember production model or its EE1 format.
Hosts must persist workshop progress and stock together when adopting
the order rules. No scores are published by this package.

## Exposed module (`Orders`)

`package.roc` exposes a single module, `Orders` (`Orders.roc`), with types
`Project`, `Progress`, `Spec`, `Receipt`, and `Failure`:

- `Orders.start({}) -> Progress`: returns `NewWorkshop`.
- `Orders.next(progress) -> List(Spec)`: returns the single active order
  (`Lanterns` "Harbor lanterns" — 5 ingots, 2 merit; `Pump` "Village water
  pump" — 12 ingots, 5 merit; `Observatory` "Hilltop observatory" — 20 ingots,
  9 merit) or `[]` once `OrdersDone`.
- `Orders.score(progress) -> U64`: cumulative lifetime merit (`0`, `2`, `7`,
  or `16`).
- `Orders.fulfill(progress, project, stored) -> Try(Receipt, Failure)`: returns
  `Ok({ progress, remaining, used, merit })` or refuses with
  `Failure.Finished`, `Failure.OutOfOrder`, or `Failure.Shortfall(U64)`.
