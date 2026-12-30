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

[`package.roc`](package.roc) exposes a single module, `Orders` ([`Orders.roc`](Orders.roc)):

- **Nominal types**:
  - `Project := [Lanterns, Pump, Observatory].{}`
  - `Progress := [NewWorkshop, LanternsDone, PumpDone, OrdersDone].{}`
  - `Spec := { project : Project, label : Str, ingots : U64, merit : U64 }.{}`
  - `Receipt := { progress : Progress, remaining : U64, used : U64, merit : U64 }.{}`
  - `Failure := [Finished, OutOfOrder, Shortfall(U64)].{}`
- **Functions**:
  - `Orders.start : {} -> Progress` — returns `Progress.NewWorkshop`.
  - `Orders.next : Progress -> List(Spec)` — returns the single active order
    (`Lanterns` `"Harbor lanterns"` — `5` ingots, `2` merit; `Pump` `"Village water pump"` — `12` ingots, `5` merit; `Observatory` `"Hilltop observatory"` — `20` ingots, `9` merit) or `[]` once `Progress.OrdersDone`.
  - `Orders.score : Progress -> U64` — cumulative lifetime merit (`0`, `2`, `7`, or `16`).
  - `Orders.fulfill : Progress, Project, U64 -> Try(Receipt, Failure)` — returns
    `Ok({ progress, remaining, used, merit })` (where `remaining = stored - spec.ingots` and `used = spec.ingots`) or refuses without changing stock or progress with `Failure.Finished`, `Failure.OutOfOrder`, or `Failure.Shortfall(spec.ingots - stored)`.

## Testing

Run with the repository-pinned Roc compiler from the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-ember-contracts/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ember-contracts/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-ember-contracts/tests/package.roc
```

- [`package.roc`](package.roc) exposes [`Orders.roc`](Orders.roc) (`0` inline `expect` assertions).
- [`tests/package.roc`](tests/package.roc) aliases `orders: "../package.roc"` and
  runs [`tests/Consumer.roc`](tests/Consumer.roc) (`6` `expect` assertions covering progression,
  cumulative merit, and refusal cases).

## Host ABI & Platform Contract

`id-ember-contracts` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Orders]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
