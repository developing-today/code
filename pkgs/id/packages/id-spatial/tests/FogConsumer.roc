import spatial.Fog
import spatial.FieldOfView
import spatial.GridLine

FogConsumer := {}.{}

bounds : GridLine.Bounds
bounds = { columns: 3, rows: 2 }

cell : U64, U64 -> GridLine.Cell
cell = |x, y| { x, y }

tiles : Fog.State -> List(U8)
tiles = |state| List.map(state.tiles, |tile| match tile {
    Fog.Tile.Unseen => 0
    Fog.Tile.Explored => 1
    Fog.Tile.Visible => 2
})

expect match Fog.empty(bounds) {
    Ok(state) => tiles(state) == [0, 0, 0, 0, 0, 0]
    _ => Bool.False
}

expect match Fog.empty(bounds) {
    Ok(state) => match Fog.observe(state, [cell(2, 1), cell(0, 0), cell(2, 1)]) {
        Ok(first) => match Fog.observe(first, [cell(1, 1), cell(0, 0)]) {
            Ok(second) => tiles(second) == [2, 0, 0, 0, 2, 1]
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Fog.empty(bounds) {
    Ok(state) => match Fog.observe(state, [cell(2, 1)]) {
        Ok(first) => match Fog.observe(first, []) {
            Ok(second) => match Fog.at(second, cell(2, 1)) {
                Ok(Fog.Tile.Explored) => tiles(second) == [0, 0, 0, 0, 0, 1]
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Fog.empty(bounds) {
    Ok(state) => match (Fog.observe(state, [cell(0, 0), cell(3, 0)]),
        Fog.observe(state, List.repeat(cell(0, 0), 8193)), Fog.at(state, cell(0, 2))) {
        (Err(Fog.Failure.Outside), Err(Fog.Failure.TooManyObservations), Err(Fog.Failure.Outside)) =>
            tiles(state) == [0, 0, 0, 0, 0, 0]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (Fog.empty({ columns: 0, rows: 1 }), Fog.empty({ columns: 65, rows: 64 }),
    Fog.empty({ columns: 4096, rows: 1 }), Fog.observe({ bounds, tiles: [] }, [])) {
    (Err(Fog.Failure.InvalidBounds), Err(Fog.Failure.InvalidBounds), Ok(edge), Err(Fog.Failure.InvalidState)) =>
        List.len(edge.tiles) == 4096
    _ => Bool.False
}

expect match (Fog.empty(bounds), FieldOfView.scan(bounds, cell(0, 0), 1, 5, |_| Bool.False),
    FieldOfView.scan(bounds, cell(2, 1), 1, 5, |_| Bool.False)) {
    (Ok(state), Ok(left), Ok(right)) => match Fog.observe(state, List.concat(left.visible, right.visible)) {
        Ok(combined) => tiles(combined) == [2, 2, 2, 2, 2, 2]
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Fog.empty(bounds) {
    Ok(state) => match Fog.observe(state, [cell(0, 0), cell(1, 0)]) {
        Ok(before) => match Fog.observe(before, [cell(1, 0), cell(2, 1)]) {
            Ok(after) => match (Fog.changes(before, after, 2), Fog.changes(before, after, 1)) {
                (Ok([{ cell: { x: 0, y: 0 }, tile: Fog.Tile.Explored },
                    { cell: { x: 2, y: 1 }, tile: Fog.Tile.Visible }]),
                    Err(Fog.DeltaFailure.ChangeLimit)) => tiles(before) == [2, 2, 0, 0, 0, 0]
                        and tiles(after) == [1, 2, 0, 0, 0, 2]
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Fog.empty(bounds) {
    Ok(state) => match (Fog.changes(state, state, 0), Fog.changes(state, { bounds, tiles: [] }, 4),
        Fog.changes(state, { bounds: { columns: 2, rows: 3 }, tiles: state.tiles }, 4)) {
        (Ok([]), Err(Fog.DeltaFailure.InvalidState), Err(Fog.DeltaFailure.DifferentBounds)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Fog.empty(bounds) {
    Ok(initial) => match Fog.observe(initial, [cell(0, 0), cell(1, 0)]) {
        Ok(before) => match Fog.observe(before, [cell(1, 0), cell(2, 1)]) {
            Ok(after) => match Fog.changes(before, after, 2) {
                Ok(delta) => match (Fog.apply_changes(before, delta, 2), Fog.apply_changes(before, delta, 1)) {
                    (Ok(rebuilt), Err(Fog.ApplyFailure.ChangeLimit)) => tiles(rebuilt) == tiles(after)
                    _ => Bool.False
                }
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    first : Fog.Change
    first = { cell: cell(1, 0), tile: Fog.Tile.Visible }
    later : Fog.Change
    later = { cell: cell(2, 1), tile: Fog.Tile.Explored }
    match Fog.empty(bounds) {
        Ok(base) => match (Fog.apply_changes(base, [], 0), Fog.apply_changes(base, [first, first], 2),
            Fog.apply_changes(base, [later, first], 2),
            Fog.apply_changes(base, [first, { ..later, cell: cell(3, 0) }], 2),
            Fog.apply_changes(base, [{ ..first, tile: Fog.Tile.Unseen }], 1)) {
            (Ok(same), Err(Fog.ApplyFailure.Unordered), Err(Fog.ApplyFailure.Unordered),
             Err(Fog.ApplyFailure.Outside), Err(Fog.ApplyFailure.Unchanged)) => tiles(same) == tiles(base)
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    square : GridLine.Bounds
    square = { columns: 2, rows: 2 }
    palette = [Fog.Tile.Unseen, Fog.Tile.Explored, Fog.Tile.Visible]
    weights = [1.U64, 3, 9, 27]
    maps = List.map_with_index(List.repeat(Bool.True, 81), |_, code| {
        state : Fog.State
        state = { bounds: square, tiles: List.map(weights, |weight|
            List.get(palette, (code / weight) % 3) ?? Fog.Tile.Unseen) }
        state
    })
    List.len(maps) == 81 and List.all(maps, |before| List.all(maps, |after| {
        # Compute the true difference count from the full independent views.
        src = tiles(before)
        dst = tiles(after)
        expected = List.fold_with_index(dst, 0.U64, |total, value, index|
            if value == (List.get(src, index) ?? 255) { total } else { total + 1 })
        match Fog.changes(before, after, expected) {
            Err(_) => Bool.False
            Ok(delta) => {
                applied = match Fog.apply_changes(before, delta, expected) {
                    Ok(rebuilt) => tiles(rebuilt) == dst
                    Err(_) => Bool.False
                }
                exact = List.len(delta) == expected
                limit = if expected == 0 { Bool.True }
                    else { match (Fog.changes(before, after, expected - 1),
                        Fog.apply_changes(before, delta, expected - 1)) {
                        (Err(Fog.DeltaFailure.ChangeLimit), Err(Fog.ApplyFailure.ChangeLimit)) => Bool.True
                        _ => Bool.False
                    } }
                applied and exact and limit
            }
        }
    }))
}

expect {
    square : GridLine.Bounds
    square = { columns: 3, rows: 3 }
    west : FieldOfView.Observer
    west = { cell: cell(0, 1), radius: 1 }
    east : FieldOfView.Observer
    east = { cell: cell(2, 1), radius: 1 }
    pillar = |p| p.x == 1 and p.y == 1
    match (Fog.empty(square), FieldOfView.scan_many(square, [west, east], 14, pillar),
        FieldOfView.scan_many(square, [east], 7, pillar)) {
        (Ok(blank), Ok(both), Ok(remaining)) => match Fog.observe(blank, both.visible) {
            Err(_) => Bool.False
            Ok(previous) => match Fog.observe(previous, remaining.visible) {
                Err(_) => Bool.False
                Ok(current) => match (Fog.changes(previous, current, 3), Fog.changes(previous, current, 2)) {
                    (Ok(delta), Err(Fog.DeltaFailure.ChangeLimit)) => {
                        exact_order = List.map(delta, |entry| (entry.cell.x, entry.cell.y)) == [(0,0), (0,1), (0,2)]
                        match Fog.apply_changes(previous, delta, 3) {
                            Err(_) => Bool.False
                            Ok(restored) => exact_order
                                and both.trace_cells == 14 and remaining.trace_cells == 7
                                and tiles(previous) == [2,0,2, 2,2,2, 2,0,2]
                                and tiles(current) == [1,0,2, 1,2,2, 1,0,2]
                                and tiles(restored) == tiles(current)
                        }
                    }
                    _ => Bool.False
                }
            }
        }
        _ => Bool.False
    }
}

expect match Fog.empty(bounds) {
    Err(_) => Bool.False
    Ok(blank) => match Fog.observe(blank, [cell(0,0), cell(1,0)]) {
        Err(_) => Bool.False
        Ok(first) => match Fog.observe(first, [cell(1,0), cell(2,1)]) {
            Err(_) => Bool.False
            Ok(before) => match Fog.history(before) {
                Err(_) => Bool.False
                Ok(saved) => match Fog.restore_history(saved) {
                    Err(_) => Bool.False
                    Ok(loaded) => match Fog.observe(loaded, [cell(1,0)]) {
                        Err(_) => Bool.False
                        Ok(now) => tiles(before) == [1,2,0,0,0,2] and tiles(loaded) == [1,1,0,0,0,1]
                            and tiles(now) == [1,2,0,0,0,1]
                    }
                }
            }
        }
    }
}

expect {
    short : Fog.History
    short = { bounds, explored: [Bool.True] }
    huge : Fog.History
    huge = { bounds: { columns: 4097, rows: 1 }, explored: [] }
    match (Fog.restore_history(short), Fog.restore_history(huge), Fog.history({ bounds, tiles: [] })) {
        (Err(Fog.Failure.InvalidState), Err(Fog.Failure.InvalidBounds), Err(Fog.Failure.InvalidState)) => Bool.True
        _ => Bool.False
    }
}

expect match Fog.empty(bounds) {
    Ok(initial) => match (Fog.observe(initial, [cell(0,0)]), Fog.observe(initial, [cell(2,1)])) {
        (Ok(local), Ok(other)) => match Fog.history(other) {
            Ok(saved) => match Fog.merge_history(local, saved) {
                Ok(joined) => match Fog.merge_history(joined, saved) {
                    Ok(again) => tiles(joined) == [2,0,0,0,0,1] and tiles(again) == tiles(joined)
                        and tiles(local) == [2,0,0,0,0,0]
                    _ => Bool.False
                }
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
    _ => Bool.False
}

expect match Fog.empty(bounds) {
    Ok(local) => {
        different : Fog.History
        different = { bounds: { columns: 2, rows: 3 }, explored: List.repeat(Bool.True, 6) }
        short : Fog.History
        short = { bounds, explored: [Bool.True] }
        invalid : Fog.History
        invalid = { bounds: { columns: 0, rows: 3 }, explored: [] }
        match (Fog.merge_history(local, different), Fog.merge_history(local, short),
            Fog.merge_history(local, invalid)) {
            (Err(Fog.HistoryFailure.DifferentBounds), Err(Fog.HistoryFailure.InvalidState),
             Err(Fog.HistoryFailure.InvalidBounds)) => tiles(local) == [0,0,0,0,0,0]
            _ => Bool.False
        }
    }
    _ => Bool.False
}

expect {
    vertical = { columns: 1, rows: 4096 }
    top = cell(0, 0)
    last = cell(0, 4095)
    observations = List.append(List.repeat(last, 8191), top)
    match (Fog.empty(vertical), Fog.empty({ columns: 1, rows: 4097 })) {
        (Ok(blank), Err(Fog.Failure.InvalidBounds)) => match Fog.observe(blank, observations) {
            Ok(seen) => match (Fog.at(seen, last), Fog.at(seen, top), Fog.at(seen, cell(0, 4094)), Fog.history(seen)) {
                (Ok(Fog.Tile.Visible), Ok(Fog.Tile.Visible), Ok(Fog.Tile.Unseen), Ok(history)) =>
                    List.len(history.explored) == 4096 and
                    (List.get(history.explored, 4095) ?? Bool.False) and (List.get(history.explored, 0) ?? Bool.False) and
                    !(List.get(history.explored, 4094) ?? Bool.True)
                _ => Bool.False
            }
            Err(_) => Bool.False
        }
        _ => Bool.False
    }
}

fog_counts : Fog.State -> (U64, U64, U64)
fog_counts = |state| match Fog.summarize(state) {
    Ok(counts) => (counts.unseen, counts.explored_only, counts.visible)
    Err(_) => (4097, 4097, 4097)
}

expect {
    fog_blank = Fog.empty(bounds) ?? crash "valid fog shape"
    fog_seen = Fog.observe(fog_blank, [cell(0, 0), cell(2, 1), cell(2, 1)]) ?? crash "valid observation"
    fog_moved = Fog.observe(fog_seen, [cell(0, 0), cell(1, 1)]) ?? crash "valid second observation"
    fog_saved = Fog.history(fog_moved) ?? crash "valid history"
    fog_loaded = Fog.restore_history(fog_saved) ?? crash "valid restore"
    fog_counts(fog_blank) == (6, 0, 0) and fog_counts(fog_seen) == (4, 0, 2)
        and fog_counts(fog_moved) == (3, 1, 2) and fog_counts(fog_loaded) == (3, 3, 0)
}

expect match (
    Fog.summarize({ bounds: { columns: 65, rows: 64 }, tiles: [] }),
    Fog.summarize({ bounds, tiles: [Fog.Tile.Unseen] }),
) {
    (Err(Fog.Failure.InvalidBounds), Err(Fog.Failure.InvalidState)) => Bool.True
    _ => Bool.False
}

region_example : Fog.State
region_example = { bounds: { columns: 3, rows: 2 }, tiles: [
    Fog.Tile.Unseen, Fog.Tile.Explored, Fog.Tile.Visible,
    Fog.Tile.Visible, Fog.Tile.Explored, Fog.Tile.Unseen,
] }

expect match (
    Fog.summarize_region(region_example, { x: 1, y: 0, width: 2, height: 2 }),
    Fog.summarize_region(region_example, { x: 2, y: 1, width: 1, height: 1 }),
    Fog.summarize_region(region_example, { x: 0, y: 0, width: 3, height: 2 }),
    Fog.summarize(region_example),
) {
    (Ok(cropped), Ok(corner), Ok(full), Ok(total)) =>
        cropped.unseen == 1 and cropped.explored_only == 2 and cropped.visible == 1
        and corner.unseen == 1 and corner.explored_only == 0 and corner.visible == 0
        and full.unseen == total.unseen and full.explored_only == total.explored_only
        and full.visible == total.visible
    _ => Bool.False
}

expect match (
    Fog.summarize_region(region_example, { x: 1, y: 0, width: 0, height: 1 }),
    Fog.summarize_region(region_example, { x: 2, y: 0, width: 2, height: 1 }),
    Fog.summarize_region(region_example, { x: 1, y: 0, width: 18446744073709551615, height: 1 }),
    Fog.summarize_region({ ..region_example, tiles: [] }, { x: 0, y: 0, width: 1, height: 1 }),
) {
    (Err(Fog.RegionFailure.InvalidRegion), Err(Fog.RegionFailure.InvalidRegion),
     Err(Fog.RegionFailure.InvalidRegion), Err(Fog.RegionFailure.State(Fog.Failure.InvalidState))) => Bool.True
    _ => Bool.False
}

expect {
    delta_demo_bounds = { columns: 3, rows: 2 }
    delta_demo_old : Fog.State
    delta_demo_old = { bounds: delta_demo_bounds, tiles: List.repeat(Fog.Tile.Unseen, 6) }
    delta_demo_new : Fog.State
    delta_demo_new = { bounds: delta_demo_bounds, tiles: [
        Fog.Tile.Visible, Fog.Tile.Explored, Fog.Tile.Unseen,
        Fog.Tile.Visible, Fog.Tile.Unseen, Fog.Tile.Visible,
    ] }
    delta_demo_view = { x: 1, y: 0, width: 2, height: 2 }
    match (
        Fog.changes_region(delta_demo_old, delta_demo_new, delta_demo_view, 2),
        Fog.changes_region(delta_demo_old, delta_demo_new, delta_demo_view, 1),
        Fog.changes_region(delta_demo_old, delta_demo_new, { x: 2, y: 1, width: 2, height: 1 }, 2),
        Fog.changes_region(delta_demo_old, delta_demo_old, delta_demo_view, 0),
    ) {
        (Ok([delta_first, delta_last]), Err(Fog.RegionDeltaFailure.ChangeLimit), Err(Fog.RegionDeltaFailure.InvalidRegion), Ok([])) =>
            delta_first.cell.x == 1 and delta_first.cell.y == 0 and delta_last.cell.x == 2 and delta_last.cell.y == 1
            and match (delta_first.tile, delta_last.tile) {
                (Fog.Tile.Explored, Fog.Tile.Visible) => Bool.True
                _ => Bool.False
            }
        _ => Bool.False
    }
}

viewport_delta_pairs : List(Fog.Change) -> List((U64, U64, U64))
viewport_delta_pairs = |delta_entries| List.map(delta_entries, |delta_entry| {
    tile_value = match delta_entry.tile {
        Fog.Tile.Unseen => 0
        Fog.Tile.Explored => 1
        Fog.Tile.Visible => 2
    }
    (delta_entry.cell.x, delta_entry.cell.y, tile_value)
})

viewport_delta_matches : Fog.State, Fog.State, List(Fog.Change), Fog.Region -> Bool
viewport_delta_matches = |prior_view, updated_view, full_delta, view_rect| {
    expected_view_delta = List.keep_if(full_delta, |entry|
        entry.cell.x >= view_rect.x and entry.cell.x < view_rect.x + view_rect.width
        and entry.cell.y >= view_rect.y and entry.cell.y < view_rect.y + view_rect.height)
    exact_cap = List.len(expected_view_delta)
    match Fog.changes_region(prior_view, updated_view, view_rect, exact_cap) {
        Err(_) => Bool.False
        Ok(actual_view_delta) => viewport_delta_pairs(actual_view_delta) == viewport_delta_pairs(expected_view_delta)
            and if exact_cap == 0 { Bool.True }
            else { match Fog.changes_region(prior_view, updated_view, view_rect, exact_cap - 1) {
                Err(Fog.RegionDeltaFailure.ChangeLimit) => Bool.True
                _ => Bool.False
            } }
    }
}

expect {
    sight_cases = [[], [cell(0, 0)], [cell(0, 0), cell(2, 1)], [cell(1, 0), cell(2, 0), cell(1, 1)]]
    match Fog.empty({ columns: 3, rows: 2 }) {
        Err(_) => Bool.False
        Ok(empty_view_fixture) => List.all(sight_cases, |first_sight| List.all(sight_cases, |next_sight|
            match Fog.observe(empty_view_fixture, first_sight) {
                Err(_) => Bool.False
                Ok(prior_view) => match Fog.observe(prior_view, next_sight) {
                    Err(_) => Bool.False
                    Ok(updated_view) => match Fog.changes(prior_view, updated_view, 6) {
                        Err(_) => Bool.False
                        Ok(full_delta) => List.all([0.U64, 1, 2], |x| List.all([0.U64, 1], |y|
                            List.all([1.U64, 2, 3], |width| List.all([1.U64, 2], |height|
                                if x + width <= 3 and y + height <= 2 {
                                    viewport_delta_matches(prior_view, updated_view, full_delta, { x, y, width, height })
                                } else { Bool.True }))))
                    }
                }
            }))
    }
}

expect {
    handoff_square : FieldOfView.ShapedObserver
    handoff_square = { cell: cell(0, 0), radius: 1, shape: FieldOfView.Shape.Square }
    handoff_diamond : FieldOfView.ShapedObserver
    handoff_diamond = { cell: cell(2, 1), radius: 1, shape: FieldOfView.Shape.Diamond }
    match (
        Fog.empty(bounds),
        FieldOfView.scan_many_shapes(bounds, [handoff_square, handoff_diamond], 100, |_| Bool.False),
        FieldOfView.scan_many_shapes(bounds, [handoff_diamond], 100, |_| Bool.False),
    ) {
        (Ok(fresh_fog), Ok(two_observers), Ok(one_observer)) =>
            match Fog.observe(fresh_fog, two_observers.visible) {
                Ok(first_fog) => match Fog.observe(first_fog, one_observer.visible) {
                    Ok(second_fog) => tiles(first_fog) == [2, 2, 2, 2, 2, 2]
                        and tiles(second_fog) == [1, 1, 2, 1, 2, 2]
                    _ => Bool.False
                }
                _ => Bool.False
            }
        _ => Bool.False
    }
}

expect {
    apply_viewport : Fog.Region
    apply_viewport = { x: 1, y: 0, width: 2, height: 1 }
    match Fog.empty(bounds) {
        Ok(apply_base) => match Fog.observe(apply_base, [cell(1, 0), cell(2, 1)]) {
            Ok(full_update) => match Fog.changes_region(apply_base, full_update, apply_viewport, 1) {
                Ok(viewport_changes) => match (
                    Fog.apply_changes_region(apply_base, viewport_changes, apply_viewport, 1),
                    Fog.apply_changes_region(apply_base, viewport_changes, apply_viewport, 0),
                    Fog.apply_changes_region(apply_base, [{ cell: cell(2, 1), tile: Fog.Tile.Visible }], apply_viewport, 1),
                    Fog.apply_changes_region(apply_base, [], { ..apply_viewport, width: 3 }, 1),
                ) {
                    (Ok(local_update), Err(Fog.ApplyRegionFailure.Apply(Fog.ApplyFailure.ChangeLimit)),
                        Err(Fog.ApplyRegionFailure.OutsideRegion), Err(Fog.ApplyRegionFailure.InvalidRegion)) =>
                        tiles(local_update) == [0, 2, 0, 0, 0, 0] and tiles(full_update) == [0, 2, 0, 0, 0, 2]
                    _ => Bool.False
                }
                _ => Bool.False
            }
            _ => Bool.False
        }
        _ => Bool.False
    }
}

redraw_region_parity : Fog.State, Fog.State, Fog.Region -> Bool
redraw_region_parity = |source_map, desired_map, view| {
    final_status = tiles(desired_map)
    oracle_tiles = List.map_with_index(tiles(source_map), |original_status, i| {
        x = i % 3
        y = i / 3
        if x >= view.x and x < view.x + view.width and y >= view.y and y < view.y + view.height {
            List.get(final_status, i) ?? original_status
        } else { original_status }
    })
    match Fog.changes_region(source_map, desired_map, view, 6) {
        Err(_) => Bool.False
        Ok(oracle_patch) => match Fog.apply_changes_region(source_map, oracle_patch, view, 6) {
            Err(_) => Bool.False
            Ok(oracle_result) => tiles(oracle_result) == oracle_tiles
        }
    }
}

expect {
    initial_tiles : List(Fog.Tile)
    initial_tiles = [Fog.Tile.Visible, Fog.Tile.Explored, Fog.Tile.Unseen, Fog.Tile.Visible, Fog.Tile.Unseen, Fog.Tile.Explored]
    updated_tiles : List(Fog.Tile)
    updated_tiles = [Fog.Tile.Explored, Fog.Tile.Visible, Fog.Tile.Visible, Fog.Tile.Explored, Fog.Tile.Unseen, Fog.Tile.Visible]
    oracle_before : Fog.State
    oracle_before = { bounds, tiles: initial_tiles }
    oracle_after : Fog.State
    oracle_after = { bounds, tiles: updated_tiles }
    List.all([0.U64, 1, 2], |x| List.all([0.U64, 1], |y|
        List.all([1.U64, 2, 3], |width| List.all([1.U64, 2], |height|
            if x + width > 3 or y + height > 2 { Bool.True }
            else { redraw_region_parity(oracle_before, oracle_after, { x, y, width, height }) }))))
}

expect {
    view_seed : Fog.State
    view_seed = { bounds, tiles: [Fog.Tile.Visible, Fog.Tile.Explored, Fog.Tile.Unseen,
        Fog.Tile.Unseen, Fog.Tile.Visible, Fog.Tile.Explored] }
    view_area : Fog.Region
    view_area = { x: 1, y: 0, width: 2, height: 2 }
    match (
        Fog.view_region(view_seed, view_area),
        Fog.view_region(view_seed, { ..view_area, x: 2 }),
        Fog.view_region({ ..view_seed, tiles: [] }, view_area),
    ) {
        (Ok([Fog.Tile.Explored, Fog.Tile.Unseen, Fog.Tile.Visible, Fog.Tile.Explored]),
            Err(Fog.RegionFailure.InvalidRegion), Err(Fog.RegionFailure.State(Fog.Failure.InvalidState))) => Bool.True
        _ => Bool.False
    }
}

view_matches_filter : Fog.State, Fog.Region -> Bool
view_matches_filter = |board, area| {
    samples = List.map_with_index(tiles(board), |status, index| {
        { col: index % board.bounds.columns, row: index / board.bounds.columns, status }
    })
    filtered = List.keep_if(samples, |sample|
        sample.col >= area.x and sample.col < area.x + area.width and
        sample.row >= area.y and sample.row < area.y + area.height)
    match Fog.view_region(board, area) {
        Ok(projected) => tiles({ ..board, tiles: projected }) == List.map(filtered, |sample| sample.status)
        Err(_) => Bool.False
    }
}

expect {
    asymmetric : Fog.State
    asymmetric = { bounds: { columns: 4, rows: 3 }, tiles: [
        Fog.Tile.Visible, Fog.Tile.Unseen, Fog.Tile.Explored, Fog.Tile.Unseen,
        Fog.Tile.Explored, Fog.Tile.Visible, Fog.Tile.Unseen, Fog.Tile.Visible,
        Fog.Tile.Unseen, Fog.Tile.Explored, Fog.Tile.Visible, Fog.Tile.Explored,
    ] }
    List.all([0.U64, 1, 2, 3], |x| List.all([0.U64, 1, 2], |y|
        List.all([1.U64, 2, 3, 4], |width| List.all([1.U64, 2, 3], |height|
            if x + width > 4 or y + height > 3 { Bool.True }
            else { view_matches_filter(asymmetric, { x, y, width, height }) }))))
}

expect {
    map_bounds = { columns: 7, rows: 6 }
    viewport = { x: 2, y: 1, width: 3, height: 4 }
    offsets = List.map_with_index(List.repeat(Bool.True, 12), |_, index| index)
    List.all(offsets, |offset| match Fog.view_cell(map_bounds, viewport, offset) {
        Ok(map_cell) => map_cell.x == 2 + offset % 3 and map_cell.y == 1 + offset / 3
            and match Fog.view_offset(map_bounds, viewport, map_cell) {
                Ok(found) => found == offset
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    })
}

expect {
    map_bounds = { columns: 7, rows: 6 }
    viewport = { x: 2, y: 1, width: 3, height: 4 }
    match (
        Fog.view_offset(map_bounds, viewport, cell(1, 2)),
        Fog.view_offset(map_bounds, viewport, cell(5, 2)),
        Fog.view_cell(map_bounds, viewport, 12),
        Fog.view_cell(map_bounds, { ..viewport, width: 0 }, 0),
        Fog.view_cell({ columns: 0, rows: 0 }, viewport, 0),
    ) {
        (Err(Fog.ViewAddressFailure.OutsideViewport), Err(Fog.ViewAddressFailure.OutsideViewport),
            Err(Fog.ViewAddressFailure.OutsideViewport), Err(Fog.ViewAddressFailure.InvalidRegion),
            Err(Fog.ViewAddressFailure.InvalidBounds)) => Bool.True
        _ => Bool.False
    }
}

expect {
    local_view = { x: 1, y: 0, width: 2, height: 2 }
    before = { bounds, tiles: List.repeat(Fog.Tile.Unseen, 6) }
    after = { bounds, tiles: [Fog.Tile.Visible, Fog.Tile.Explored, Fog.Tile.Unseen,
        Fog.Tile.Unseen, Fog.Tile.Unseen, Fog.Tile.Visible] }
    match (
        Fog.view_changes(before, after, local_view, 2),
        Fog.view_changes(before, after, local_view, 1),
        Fog.view_changes(before, before, local_view, 0),
    ) {
        (Ok([first, last]), Err(Fog.RegionDeltaFailure.ChangeLimit), Ok([])) =>
            first.offset == 0 and last.offset == 3 and match (first.tile, last.tile) {
                (Fog.Tile.Explored, Fog.Tile.Visible) => Bool.True
                _ => Bool.False
            }
        _ => Bool.False
    }
}

# Apply the emitted local offsets to a render buffer and compare with a
# full redraw, across observation handoffs and overlapping viewports.
local_redraw_matches : Fog.State, Fog.State, Fog.Region -> Bool
local_redraw_matches = |prior, updated, viewport| match (
    Fog.view_region(prior, viewport), Fog.view_region(updated, viewport),
    Fog.view_changes(prior, updated, viewport, 6),
) {
    (Ok(before), Ok(after), Ok(changes)) => {
        patched = List.map_with_index(before, |old, index|
            List.fold(changes, old, |tile, change| if change.offset == index { change.tile } else { tile }))
        to_numbers = |statuses| List.map(statuses, |tile| match tile {
            Fog.Tile.Unseen => 0.U64
            Fog.Tile.Explored => 1
            Fog.Tile.Visible => 2
        })
        to_numbers(patched) == to_numbers(after)
    }
    _ => Bool.False
}

expect {
    observations = [[], [cell(0, 0)], [cell(1, 0), cell(2, 1)], [cell(2, 0), cell(0, 1)]]
    viewports = [
        { x: 0, y: 0, width: 3, height: 2 },
        { x: 1, y: 0, width: 2, height: 2 },
        { x: 0, y: 1, width: 3, height: 1 },
        { x: 2, y: 1, width: 1, height: 1 },
    ]
    match Fog.empty(bounds) {
        Err(_) => Bool.False
        Ok(blank) => List.all(observations, |initial| match Fog.observe(blank, initial) {
            Err(_) => Bool.False
            Ok(prior) => List.all(observations, |following| match Fog.observe(prior, following) {
                Err(_) => Bool.False
                Ok(updated) => List.all(viewports, |viewport| local_redraw_matches(prior, updated, viewport))
            })
        })
    }
}

## A regional redraw is a canonical change, not an idempotent set operation.
expect {
    viewport : Fog.Region
    viewport = { x: 1, y: 0, width: 1, height: 1 }
    match Fog.empty(bounds) {
        Err(_) => Bool.False
        Ok(base) => {
            patch = [{ cell: cell(1, 0), tile: Fog.Tile.Visible }]
            match Fog.apply_changes_region(base, patch, viewport, 1) {
                Err(_) => Bool.False
                Ok(changed) => match (
                    Fog.apply_changes_region(changed, patch, viewport, 1),
                    Fog.apply_changes_region(changed, [], viewport, 0)) {
                    (Err(Fog.ApplyRegionFailure.Apply(Fog.ApplyFailure.Unchanged)), Ok(unchanged)) =>
                        tiles(unchanged) == [0, 2, 0, 0, 0, 0]
                    _ => Bool.False
                }
            }
        }
    }
}
