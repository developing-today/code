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
  `cancel(state, source)`, and `axes(state)` (returning `{ x : I64, y : I64 }`
  with east/south positive and opposite directions cancelling per axis).
  Exported nominal types: `Source` (`Keyboard`, `Pad`, `Touch`), `Direction`
  (`North`, `East`, `South`, `West`), `Held` (`{ north, east, south, west }`),
  `State` (`{ keyboard, pad, touch }`), and `Axes` (`{ x, y }`).
- **`Contacts`**: `start({})`, `count(state)`, `hold(state, id, direction)`
  (returning `Try(State, Failure)`), `release(state, id)`, and
  `project(contacts_state, direction_state)` (replaces only the `touch` source
  on `DirectionInput.State`). Exported nominal types: `Contact`
  (`{ id, direction }`), `State` (`{ contacts }`), and `Failure`
  (`AtCapacity`).
