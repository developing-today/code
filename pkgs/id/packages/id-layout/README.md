# id-layout

Turn a recursive layout tree and an explicit parent rectangle into slots without touching any platform UI.

- [Layout](Layout.roc): solve splits, grids and presets into rectangles with active flags. Pass the actual parent origin and extent; a zero-sized extent is valid input. The consumer checks that the thirds presets leave neither gaps nor overlaps.

Viewport extents are clipped at the exclusive coordinate ceiling (one past
`U32.max`). Empty trailing slots can share the maximum origin; a hit test
ignores them, as it does inactive tabs. Ordinary slot edges are half-open,
so the right or bottom edge belongs to the next slot, if any.

The [manifest](package.roc) declares no package dependencies; this code performs no host effects.

## Consumer example

Use `layout` as the alias in your package manifest (see [test manifest](tests/package.roc)). These excerpts are from the compiled [external consumer](tests/Consumer.roc).

```roc
import layout.Layout
```

```roc
covers_thirds : Bool, U32, U32 -> Bool
covers_thirds = |vertical, width, height| {
    origin_x = 17.U32
    origin_y = 23.U32
    parent = { x: origin_x, y: origin_y, width, height }
    tree = if vertical { Layout.preset_thirds_v } else { Layout.preset_thirds_h }
    slots = Layout.solve(tree, parent)
    origin = if vertical { origin_y } else { origin_x }
    end = origin + if vertical { height } else { width }
    folded = List.fold(slots, { next: origin, valid: Bool.True }, |acc, slot| {
        start = if vertical { slot.rect.y } else { slot.rect.x }
        span = if vertical { slot.rect.height } else { slot.rect.width }
        same_plane = if vertical {
            slot.rect.x == origin_x and slot.rect.width == width
        } else {
            slot.rect.y == origin_y and slot.rect.height == height
        }
        valid = acc.valid and slot.active and same_plane and start == acc.next and start + span <= end
        { next: start + span, valid }
    })
    folded.valid and folded.next == end and List.len(slots) == 3
}
```

`Layout.intersect_rect` intersects two half-open rectangles and
reports `Empty` for zero overlap, including edge-only contact. It
clips extents at the coordinate ceiling. Use `Layout.clip_active_slots`
to crop a solved layout to a local viewport without changing slot IDs
or display order. Inactive and off-viewport slots are omitted. The
result does not mutate the layout tree or adjust host focus.

`Layout.focus_step(slots, current_id, direction)` finds the next
eligible slot in solved display order, wrapping in either direction.
Only active slots with nonzero width and height are eligible. Missing
or stale focus starts at the first eligible slot, and no eligible
slot returns `NotFound`. Pass viewport-clipped slots to limit
navigation to the visible region. This selects a slot only; the host
owns key handling and moving actual focus.

`Layout.focus_endpoint(slots, Layout.FocusEndpoint.First)` selects
the first eligible slot; `Last` selects the last. This gives clients
a Home/End-style target without requiring previous focus. It uses
the same eligibility and `NotFound` result as `focus_step`.

`Layout.total_active_area_checked` sums slot areas and returns
`Overflow` if the exact total cannot fit U64. The convenience
`total_active_area` saturates at U64 max in that case. Both ignore
inactive slots and count overlapping active areas separately.

## Constructors, presets, queries, breakpoints, and JSON

- **Constructors & depth bound**: `Layout.leaf(slot_id, app_id, session_id, title)` and `Layout.leaf_full(data)` construct leaf nodes; tree traversal is bounded by `Layout.max_depth` (`64`).
- **Built-in presets**: `Layout.preset_names` lists the 12 presets (`single`, `split_v`, `split_h`, `quarters`, `thirds_v`, `thirds_h`, `1m3`, `2m3`, `side_panel`, `multi_side_panel`, `tabbed`, `id_default_home`). `Layout.preset(name)` resolves them (also accepting the `"id-default-home"` alias) and returns `UnknownPreset` otherwise; each preset is also exported directly as `Layout.preset_<name>`.
- **Slot lookup & filtering**: `Layout.hit_test(slots, x, y)`, `Layout.find_slot(slots, slot_id)`, and `Layout.find_slot_by_session(slots, session_id)` return `Try(ResolvedSlot, [NotFound])`; `Layout.active_slots(slots)`, `Layout.active_slot_ids(slots)`, `Layout.focus_eligible(slot)`, `Layout.collect_slots(node)`, and `Layout.slot_ids(node)` inspect active, focus-eligible, and leaf entries in deterministic order.
- **Geometry helpers & nominal types**: `Layout.rect_area(rect)` computes exact `U64` area without overflow, `Layout.rect_contains_point(rect, x, y)` performs a half-open point-in-rectangle check without `U32` addition overflow, `Layout.rect_is_empty(rect)` checks for zero width or height, `Layout.rect_contains_rect(outer, inner)` checks overflow-safe containment for non-empty rectangles, `Layout.rect_inset(rect, pad)` shrinks all four sides by `pad` (clamping width/height to zero on collapse), and `Layout.rect_union(first, second)` computes the smallest enclosing bounding rectangle using `clip_extent` overflow guards (ignoring an empty input); exported nominal types also include `EmbedMode` (`Embed`, `Integrate`) and `FocusDirection` (`Forward`, `Backward`).
- **Span partitioning**: `Layout.partition_span(total, weights, count)` (`U32, List(U16), U64 -> List(U32)`) partitions `total` integer units across `count` buckets proportionally to `weights`, guaranteeing `sum(result) == total` with zero gaps and zero division by zero (all-zero weights fall back to equal shares).
- **Responsive breakpoints**: `Layout.breakpoint_px` (`XL >= 1280`, `LG >= 1024`, `MD >= 640`, else `SM`) and `Layout.breakpoint_cols` (`XL >= 120`, `LG >= 90`, `MD >= 60`, else `SM`) classify viewports; `Layout.split_for_breakpoint(node, bp)` splits a layout into switchable `PageView` pages while preserving `slot_id` and `session_id`.
- **JSON serialization**: `Layout.encode(node)` and `Layout.decode(str)` (`Try(LayoutNode, [InvalidJson])`) round-trip layout trees.

## Track allocation ([FlexTrack.roc](FlexTrack.roc))

Pure 1D deterministic track distribution and gap/clamping helpers for cross-platform layouts.

- **Types**:
  - `SplitTwo : { first : U64, second : U64, gap : U64 }`
  - `TrackBounds : { min_size : U64, max_size : U64 }`
- **Functions**:
  - `FlexTrack.clamp_size : U64, TrackBounds -> U64` — Clamps a track size into `[bounds.min_size, bounds.max_size]` (when `min_size > max_size`, `min_size` wins).
  - `FlexTrack.available_space : U64, U64, U64 -> U64` — Computes usable content space after subtracting `(count - 1) * gap` from `total`, saturating at `0` (and returning `total` when `count <= 1`).
  - `FlexTrack.split_two : U64, U64, U64, U64 -> Try(SplitTwo, [ZeroWeight])` — Splits `total` across two weighted tracks separated by `gap`, assigning any integer division remainder to `first`, or returning `Err(ZeroWeight)` when `weight_a + weight_b == 0`.
  - `FlexTrack.equal_track_size : U64, U64, U64, U64 -> Try(U64, [ZeroCount, OutOfRange])` — Computes the exact size of track `index` across `count` tracks with `gap`, distributing any remainder `+1` to the first `rem` tracks, or returning `Err(ZeroCount)` (`count == 0`) or `Err(OutOfRange)` (`index >= count`).

## Testing

Run with the repository-pinned Roc compiler on Fleet:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-layout/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-layout/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-layout/tests/package.roc
```

The [test manifest](tests/package.roc) aliases `layout: "../package.roc"` and runs 49 consumer `expect` assertions:

- [Consumer](tests/Consumer.roc) (20 `expect` assertions)
- [FlexTrack2320z](tests/FlexTrack2320z.roc) (21 `expect` assertions, including odd-remainder checks)
- [LayoutBoundary1820z](tests/LayoutBoundary1820z.roc) (5 `expect` assertions covering exact slot geometry)
- [LayoutPresets0526z](tests/LayoutPresets0526z.roc) (3 `expect` assertions covering the built-in preset list)

Alongside 64 inline `expect` assertions in [Layout.roc](Layout.roc) (51) and [FlexTrack.roc](FlexTrack.roc) (13), for 113 total.

## Host ABI & Platform Contract

`id-layout` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Layout, FlexTrack]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Automated checks and scheduled runs covering `pkgs/id` packages are tracked in
the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
