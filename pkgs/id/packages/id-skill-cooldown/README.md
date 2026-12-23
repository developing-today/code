# Skill cooldown

Give a game ability 1–64 charges and a refill delay of 1–1,000,000
simulation ticks. Spending starts a timer if full; spending during an
existing refill does not reset it. Charges recover sequentially. A full
ability banks no time. Advance accepts a large tick jump and works in
bounded time without treating a wall clock as game state.

Actions validate the state and return a replacement or an explicit
error. There are no real-time timers, input devices, or graphical hosts.

Roster groups up to 16 uniquely named abilities. It reports status and
spends a charge by ID, while advance delivers the same tick count to all
timers. The input order is retained and independent timers can have
separate delays. Refused actions do not modify the prior roster.

A HUD can call `Cooldown.ticks_until` for the number of ticks until
a requested charge count is available. It returns zero if ready, and
reports an explicit error for targets beyond capacity. It does not
consume charges or advance the simulation.

Roster exposes the same read-only forecast by ability ID and distinguishes
unknown abilities from a charge count above capacity.

Use `Roster.spend_batch` for an action that consumes several charges at
once. It accepts up to 16 ability IDs in order, including repeated IDs
for multiple charges on one ability. If any spend fails, no replacement
roster is returned. An empty batch is a no-op.

## Exported API

- **`Cooldown`**: `start`, `spend`, `ticks_until`, `advance`, `reset`, and
  read-only queries `can_spend`, `is_full`, `is_empty`, and `missing_charges`.
- **`Roster`**: `start`, `status`, `ticks_until`, `spend`, `spend_batch`,
  `advance`, and read-only queries `ability_count`, `has_ability`, `can_spend`,
  `ready_ids`, and `all_full`.
