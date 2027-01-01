# Directional input

Pure arbitration for a keyboard, controller D-pad, and on-screen controls.
One source releasing a direction does not cancel another source holding it.
Opposite directions cancel; orthogonal directions produce diagonals.
Coordinates are signed unit steps, east and south positive. Games decide
how to normalize diagonal speed.

The host normalizes one aggregate state per source, including multiple
fingers on the touch surface, before calling set. Call cancel for
controller disconnect or touch cancellation and start on focus loss.
This package does not connect to native input APIs or deploy a host.

The optional Contacts module tracks at most 16 normalized pointer IDs.
A pointer dragging to a new direction replaces just its own hold.
Releasing one finger leaves other fingers active. Project the contacts
onto DirectionInput to replace only the touch state; clear the contacts
on focus loss. Unknown releases are harmless; overflow leaves state intact.

## Exported API and nominal types

- **[`DirectionInput`](DirectionInput.roc)**: `start({})`, `set(state, source, direction, held)`,
  `cancel(state, source)`, `cancel_all(state)` / `clear_all(state)` (releases all three sources), `source_held(state, source)`,
  `axes(state)` (returning `{ x : I64, y : I64 }` with east/south positive and
  opposite directions cancelling per axis), and query helpers
  `is_held(state, direction)`, `any_held(state)`, and `is_neutral(state)`
  (true when both combined axes are zero).
  Exported nominal types: `Source` (`Keyboard`, `Pad`, `Touch`), `Direction`
  (`North`, `East`, `South`, `West`), `Held` (`{ north, east, south, west }`),
  `State` (`{ keyboard, pad, touch }`), and `Axes` (`{ x, y }`).
- **[`Contacts`](Contacts.roc)**: `start({})`, `count(state)`, `is_empty(state)`, `is_full(state)`, `has_contact(state, id)`,
  `is_holding(state, id)`, `direction_of(state, id)` (returning
  `Try(DirectionInput.Direction, [Missing])`), `latest(state)` (returning
  `Try(Contact, [Empty])`), `hold(state, id, direction)` (returning
  `Try(State, Failure)`), `release(state, id)`, `clear(state)`, and
  `project(contacts_state, direction_state)` (replaces only the `touch` source
  on `DirectionInput.State`). Exported nominal types: `Contact`
  (`{ id, direction }`), `State` (`{ contacts }`), and `Failure`
  (`AtCapacity`).

## Testing

Run both the inline package suite and the external consumer suite from the repository root with the repository-pinned Roc compiler on Fleet:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-directional-input/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-directional-input/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-directional-input/tests/package.roc
```

[`package.roc`](package.roc) exposes `[DirectionInput, Contacts]` with zero dependencies and carries 11 inline `expect` assertions ([`Contacts.roc`](Contacts.roc): 7, [`DirectionInput.roc`](DirectionInput.roc): 4). The [test manifest](tests/package.roc) mounts `input: "../package.roc"` and runs 19 `expect` assertions across three modules (30 total across package and consumer suites):

- [`tests/Consumer.roc`](tests/Consumer.roc) (8 `expect`s)
- [`tests/ContactsConsumer.roc`](tests/ContactsConsumer.roc) (8 `expect`s)
- [`tests/DirectionInput0014z.roc`](tests/DirectionInput0014z.roc) (3 `expect`s covering independent sources, axis cancellation, and reset)

## Host ABI & Platform Contract

`id-directional-input` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[DirectionInput, Contacts]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
