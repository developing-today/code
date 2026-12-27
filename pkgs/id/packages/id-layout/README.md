# id-layout

Turn a recursive layout tree and an explicit parent rectangle into slots without touching any platform UI.

- `Layout`: solve splits, grids and presets into rectangles with active flags. Pass the actual parent origin and extent; a zero-sized extent is valid input. The consumer checks that the thirds presets leave neither gaps nor overlaps.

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

## Unexported modules on disk

`package.roc` currently exports only `Layout`. `FlexTrack.roc` exists in the package directory but is not yet exported in `package.roc`, and `tests/FlexTrack2320z.roc`, `tests/LayoutBoundary1820z.roc`, and `tests/LayoutPresets0526z.roc` are not yet wired into `tests/package.roc`.
