# id-sim-sdk

The pure `BitBoard` primitive packs an 8×8 board into one `U64`. The least significant bit is the top-left cell, and `slot(x, y)` maps checked coordinates to a row-major bit. Use `insert`, `remove`, `toggle`, and `contains` for checked access to a slot. Slots above 63 fail rather than wrapping. Set algebra operates on a full word. Cardinal steps drop cells crossing any edge, and `neighbors` returns the union of all four steps (including occupied neighbors where appropriate).

`Fixed` provides signed Q16.16 values backed by an `I32` (65,536 raw units per whole unit). Addition, subtraction and negation return `Overflow` rather than wrapping. Multiplication and division keep `I64` intermediates and truncate the result toward zero; division by zero is distinct from overflow. The native raw range is −2,147,483,648 to 2,147,483,647.

Use `BitBoard.reachable_within(seeds, passable, moves)` for bounded cardinal reachability on an 8×8 board. Blocked seeds are ignored, edges never wrap, and a settled frontier stops even with a very large move limit.

`DenseGrid` stores generic values in row-major order. Construction requires nonzero dimensions, an explicit caller cell budget, and a maximum of 65,536 cells. Use `filled` or an exact-length `from_cells` import, then check coordinates with `get`, `set` or `replace`. A replacement also returns the previous cell. The grid does not grow or wrap on access. Use `copy_within` to copy an in-bounds rectangle to a destination in the same grid under a write budget. Overlaps read from the original snapshot; the source outside the destination is left alone, and no intermediate viewport grid is allocated. Use `fill_rectangle` for a solid edit under the same write budget. It reuses one fill row for a partial rectangle instead of materializing a complete patch grid.

`SparseSet` maps caller-owned integer keys to a compact pair of dense key and component lists. An explicit occupancy limit is independent of key order. Replacing an existing component does not use another slot; removing one swaps in the last component and repairs its lookup. Do not treat dense indices as stable identities. Roc can reuse list storage when uniquely owned, but callers retaining an old value may incur copies. `Entities` provides reusable IDs with generations for one registry lineage. A stale handle cannot retire a newer occupant; a slot permanently exhausts at the maximum generation. Validate a handle before using its ID to touch caller-owned component sets. The registry does not automatically clear components on retirement. `ComponentWorld` composes one typed component column with the registry. It validates each handle's generation before access, and retiring a live entity also drops its component. Entity capacity and component capacity are separate. `Kinematics.step` advances a position and velocity using caller-supplied fixed-point duration and acceleration. It updates velocity before position (semi-implicit Euler), truncates at the Q16.16 boundary, and refuses negative duration or an overflow in either axis. It does not read a clock or resolve collisions.

`MotionBatch.step` composes that checked motion with a world of bodies. Give it a bounded list of entity handles and accelerations; it applies at most one control per entity and leaves unselected bodies alone. Invalid handles, duplicate entities, missing components and arithmetic errors fail the whole frame without exposing a partial successor.

### Replay saved motion from a checkpoint

Pass the checkpoint world and the recorded frames in order to
`MotionBatch.replay(world, frames, max_frames, max_controls)`. Each frame
stores its controls and fixed-point duration. The caller's limits can be
smaller than the SDK limits: 256 frames, 16,384 controls in total, and
4,096 controls in any one frame. Empty frames still count as frames.

Replay checks the whole-tape counts before stepping. If either count
exceeds its limit, `OverBudget` has no frame index. If applying a frame
fails (including when it exceeds the per-frame control limit),
`InvalidFrame` includes the zero-based index in this batch and the
underlying reason. Neither error returns a partially updated world.

To replay across two segments, feed the first successful world into the
second call. Add the second segment's starting index to a reported
frame index to locate the failure in the full recording. For an
all-or-nothing restore, keep intermediate worlds private and publish
only the final successful world: the second call cannot undo a world
already published by the caller.

`SimSnapshot` provides zero-dependency 64-bit FNV-1a checksums (`fnv_offset`, `fnv_step`, `fnv1a64`, `checksum_str`, `checksum_u64s`, `checksum_fixed`, `checksum_hex`, `hex_u64`), deterministic seed mixing (`mix_seed`), and self-verifying snapshot envelopes (`encode_envelope`, `decode_envelope`, `verify_envelope` returning `InvalidFormat` or `ChecksumMismatch`, `is_valid_envelope`, and `same_state`).

Multi-component ECS queries, scheduling, and host integration are out of scope.

Use `ComponentWorld.put_rows` for a bounded atomic edit of one component column. Use live handles from the same world in increasing entity-ID order. A duplicate, stale handle, or capacity failure returns no partial world. The caller budget and 256-row SDK limit both apply.

Use `get_wrapped_signed` or `wrapped_window_signed` if world or camera origins can go below zero. Each axis wraps independently and the viewport keeps the same caller-provided cell budget.

Use `Kinematics.box_enclosure` for a dirty region or a coarse box containing two placements. It preserves exact endpoints and refuses inverted inputs; the enclosed region is not a collision verdict.

For a non-wrapping viewport with a signed origin, DenseGrid.clipped_window_signed returns the visible cells and the number of columns and rows skipped from the requested origin. Its budget counts only copied cells; use wrapped_window_signed when edges should wrap instead.

Use `DenseGrid.fill_rectangle_clipped` for a solid brush with a signed origin. Only cells inside the map are written and charged to the budget; the requested off-map area is not allocated. An empty brush returns `Empty`, and an entirely off-map brush returns `Outside`. Use `fill_rectangle` if the whole rectangle must fit.

`BitBoard` also exposes `symmetric_difference` (bitwise XOR), `is_subset` (`True` when every occupied cell in `left` is also occupied in `right`), `overlaps` (`True` when two boards share at least one occupied cell), `to_slots` (occupied `0..63` indices in ascending row-major order), `rotate_counter_clockwise` (counter-clockwise quarter-turn with `y` increasing downward), and `mirror_rows` (top/bottom reflection within each column).

`BitBoard.occupied_bounds` returns the smallest _inclusive_ rectangle
around a nonempty 8×8 occupancy mask. Empty masks return `Err(Empty)`.
A single occupied cell has equal left/right and top/bottom edges. The
scan checks just eight row/column mask pairs and never allocates a grid.

`BitBoard.shortest_path(start, goals, passable, max_cells)` reconstructs
one shortest cardinal path on the 8×8 board, including both endpoints.
At each tie it chooses the lowest row-major slot among optimal next
moves. The result is a list of slots; horizontal movement never wraps.
The caller's cell budget includes the starting cell. An unreachable
or over-budget request yields no partial route.

`DenseGrid.set_cells(grid, edits, max_changed)` applies a sparse batch
of point replacements. Edits must be in strictly increasing row-major
order; duplicate, reversed or outside points fail without returning a
partial grid. Every entry counts toward both the caller's budget and
the 256-edit cap, even if the new value equals the old one. An empty
batch returns the original valid grid.

`DenseGrid.changed_cells(before, after, max_changed, same)` builds
a row-major replacement patch for `set_cells` between matching shapes.
An over-budget diff is refused rather than truncated; the 256-edit
absolute limit matches the apply operation. Cells considered equal
by the supplied predicate are intentionally left untouched.

`MotionBatch.step_idle` checks its per-call and SDK control limits,
then duration, before allocating any zero-acceleration control list.
Oversized calls are refused with `OverBudget` even if the duration
would also be refused.

`MotionBatch.replay_budget(frames, max_frames, max_controls)` reports
aggregate usage and headroom using the same limits as replay. It does
not step a world or check per-frame durations, control IDs, or step limits.
A successful budget report is not a guarantee that replay succeeds.

## Exported Module Surface

- **`BitBoard`**: `empty`, `from_mask`, `to_mask`, `slot`, `contains`, `insert`, `remove`, `toggle` (`Outside`), `union`, `intersect`, `difference`, `symmetric_difference`, `is_subset`, `overlaps`, `to_slots`, `count`, `occupied_bounds` (`Empty`), `rotate_clockwise`, `rotate_counter_clockwise`, `mirror_columns`, `mirror_rows`, `step`, `neighbors`, `neighbors_eight`, `reachable_within`, `shortest_steps`, `shortest_goals`, `shortest_first_moves`, `shortest_route` (`Outside`/`Unreachable`), `shortest_path`.
- **`Fixed`**: `scale`, `zero`, `one`, `half`, `neg_one`, `from_raw`, `to_raw`, `from_int`, `to_int`, `floor_int`, `ceil_int`, `round_int_even`, `is_zero`, `is_positive`, `is_negative`, `frac`, `add`, `sub`, `negate`, `abs`, `sign`, `min`, `max`, `clamp` (`InvalidRange`), `mul`, `sum_products`, `difference_products`, `div` (`Overflow`/`DivideByZero`), `sqrt` (`NegativeInput`/`Overflow`), `hypot`, `lerp` (`Overflow`).
- **`DenseGrid`**: `filled`, `from_cells`, `dimensions`, `len`, `contains`, `count_if`, `values`, `get`, `replace`, `set`, `update` (`Outside`), `set_cells`, `changed_cells`, `window`, `clipped_window`, `clipped_window_signed`, `get_wrapped`, `wrapped_window`, `get_wrapped_signed`, `wrapped_window_signed`, `paste`, `paste_clipped`, `fill_rectangle`, `fill_rectangle_clipped`, `copy_within`, `rotate_clockwise`, `rotate_counterclockwise`, `rotate_half_turn`, `transpose`, `flip_horizontal`, `flip_vertical`.
- **`SparseSet`**: `empty` (`InvalidLimits`), `max_key_limit`, `key_limit`, `capacity`, `len`, `is_empty`, `is_full`, `remaining_capacity`, `contains`, `dense_keys`, `dense_items`, `ordered_entries` (`OverSnapshotBudget`/`InvalidStore`), `ordered_page`, `ordered_page_in`, `get` (`Outside`/`Missing`), `put` (`Outside`/`Full`), `swap_values` (`Outside`/`Missing`), `remove` (`Outside`/`Missing`).
- **`Entities`** (types: `Handle`, `Slot`, `Registry`): `empty` (`InvalidLimit`), `max_limit`, `count`, `capacity`, `allocated_slots`, `is_empty`, `recycled_count`, `exhausted_count`, `remaining_capacity`, `is_full`, `generation_of` (`NotLive`), `handle_of` (`NotLive`), `same_handle`, `slot_status`, `is_live`, `live_handles` (`OverBudget`), `spawn` (`Full`), `retire` (`Stale`).
- **`ComponentWorld`**: `max_batch_rows` (`256`), `empty` (`InvalidLimits`), `entity_count`, `component_count`, `bare_entity_count`, `is_empty`, `is_live`, `spawn`, `spawn_with` (`Full`), `has_component`, `get`, `get_or`, `put`, `update`, `put_rows`, `take_component`, `remove_component` (`Stale`), `swap_components`, `component_rows`, `select_rows`, `retire`.
- **`Kinematics`** (types: `Vec2`, `Body`): `zero`, `vec2`, `body`, `stationary`, `is_zero`, `speed` (`Overflow`), `distance` (`Overflow`), `box_is_valid`, `add`, `sub`, `negate`, `scale`, `magnitude`, `dot`, `cross`, `lerp` (`InvalidFraction`/`Overflow`), `within_radius`, `within_manhattan_radius`, `within_chebyshev_radius` (`NegativeRadius`), `boxes_overlap`, `box_intersection`, `box_enclosure`, `nearest_box_point`, `box_contains_point` (`InvalidBounds`), `circle_intersects_box` (`InvalidBounds`/`NegativeRadius`), `step` (`NegativeDuration`/`Overflow`), `clamp_raw`, `advance_axis`.
- **`MotionBatch`** (types: `Control`, `Failure`, `Frame`, `FrameError`, `ReplayFailure`, `ReplayBudget`): `max_step_controls`, `max_replay_frames`, `max_replay_controls`, `zero_vec`, `idle_control`, `step_budget`, `step`, `step_idle`, `advance`, `replay_budget`, `replay`, `is_empty_frame`, `max_frame_controls`, `has_non_negative_durations`, `total_controls`, `total_duration` (`NegativeDuration`/`Overflow`).
- **`SimSnapshot`** (type: `Snapshot`): `format_version`, `max_envelope_bytes`, `max_values`, `fnv_offset`, `fnv_step`, `fnv1a64`, `checksum_str`, `checksum_u64s`, `checksum_fixed`, `checksum_hex`, `hex_u64`, `mix_seed`, `derive_seeds`, `encode_envelope`, `decode_envelope`, `verify_envelope`, `is_valid_envelope`, `same_state`, `value_count`, `is_empty_state`, `reencode`.

## Testing

```sh
cd pkgs/id/packages/id-sim-sdk
roc test tests/package.roc
```

The [consumer suite](tests/package.roc) exposes 20 test modules (`Consumer`,
`ComponentConsumer`, `DenseConsumer`, `EntitiesConsumer`, `FixedConsumer`,
`KinematicsConsumer`, `MotionConsumer`, `SimSnapshotConsumer`, `SparseConsumer`,
`DistanceConsumer`, `FixedSqrtConsumer`, `MagnitudeConsumer`, `DotConsumer`,
`CrossConsumer`, `LerpConsumer`, `RadiusConsumer`, `CircleBoxConsumer`,
`FirstMovesConsumer`, `KinematicsVecOpsConsumer`, and `Fixed0014z`, covering
fixed-point bounds, rounding, checked arithmetic, and invalid input handling).

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)
