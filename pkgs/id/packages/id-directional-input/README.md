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

- **`DirectionInput`**: `start({})`, `set(state, source, direction, held)`,
  `cancel(state, source)`, `cancel_all(state)` / `clear_all(state)` (releases all three sources), `source_held(state, source)`,
  `axes(state)` (returning `{ x : I64, y : I64 }` with east/south positive and
  opposite directions cancelling per axis), and query helpers
  `is_held(state, direction)`, `any_held(state)`, and `is_neutral(state)`
  (true when both combined axes are zero).
  Exported nominal types: `Source` (`Keyboard`, `Pad`, `Touch`), `Direction`
  (`North`, `East`, `South`, `West`), `Held` (`{ north, east, south, west }`),
  `State` (`{ keyboard, pad, touch }`), and `Axes` (`{ x, y }`).
- **`Contacts`**: `start({})`, `count(state)`, `is_empty(state)`, `is_full(state)`, `has_contact(state, id)`,
  `is_holding(state, id)`, `direction_of(state, id)` (returning
  `Try(DirectionInput.Direction, [Missing])`), `latest(state)` (returning
  `Try(Contact, [Empty])`), `hold(state, id, direction)` (returning
  `Try(State, Failure)`), `release(state, id)`, `clear(state)`, and
  `project(contacts_state, direction_state)` (replaces only the `touch` source
  on `DirectionInput.State`). Exported nominal types: `Contact`
  (`{ id, direction }`), `State` (`{ contacts }`), and `Failure`
  (`AtCapacity`).

## Testing

Run with the repository-pinned Roc compiler on Fleet:

```sh
roc test pkgs/id/packages/id-directional-input/tests/package.roc
```

`tests/package.roc` currently exports `[Consumer, ContactsConsumer]`
(`tests/Consumer.roc` with 8 `expect` assertions and
`tests/ContactsConsumer.roc` with 8 `expect` assertions). One additional
on-disk test module — `tests/DirectionInput0014z.roc` (3 `expect` assertions)
— is present under `tests/` but is not yet exported by `tests/package.roc`,
so `roc test` does not execute it until it is wired into `tests/package.roc`.
