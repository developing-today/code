import GridLine

## In-memory exploration for one observer or team; callers provide vision.
Fog := {}.{
    Tile := [Unseen, Explored, Visible].{}
    State := { bounds : GridLine.Bounds, tiles : List(Tile) }.{}
    Failure := [InvalidBounds, InvalidState, TooManyObservations, Outside].{}

    empty : GridLine.Bounds -> Try(State, Failure)
    empty = |bounds| {
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else { Ok({ bounds, tiles: List.repeat(Tile.Unseen, bounds.columns * bounds.rows) }) }
    }

    ## Replace current sight, keeping exploration history. A combined
    ## list from multiple same-team views is accepted in any order.
    observe : State, List(GridLine.Cell) -> Try(State, Failure)
    observe = |state, visible| {
        bounds = state.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else if List.len(visible) > 8192 { Err(Failure.TooManyObservations) }
        else if List.any(visible, |cell| !inside(bounds, cell)) { Err(Failure.Outside) }
        else {
            current = List.fold(visible, Dict.empty(), |result, cell|
                Dict.insert(result, cell.y * bounds.columns + cell.x, Bool.True))
            tiles = List.map_with_index(state.tiles, |old, index| {
                if Dict.contains(current, index) { Tile.Visible }
                else { match old {
                    Tile.Unseen => Tile.Unseen
                    _ => Tile.Explored
                } }
            })
            Ok({ bounds, tiles })
        }
    }

    Summary := { unseen : U64, explored_only : U64, visible : U64 }.{}

    ## Count the three disjoint tile states of this supplied map.
    ## A visible tile is known, but does not count as explored_only.
    summarize : State -> Try(Summary, Failure)
    summarize = |state| {
        bounds = state.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else { Ok(List.fold(state.tiles, zero_summary, tally)) }
    }

    Region := { x : U64, y : U64, width : U64, height : U64 }.{}
    RegionFailure := [State(Failure), InvalidRegion].{}

    ## Count a nonempty, wholly contained half-open viewport.
    summarize_region : State, Region -> Try(Summary, RegionFailure)
    summarize_region = |state, region| {
        bounds = state.bounds
        if !valid(bounds) { Err(RegionFailure.State(Failure.InvalidBounds)) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows {
            Err(RegionFailure.State(Failure.InvalidState))
        } else if !valid_viewport(bounds, region) { Err(RegionFailure.InvalidRegion) }
        else { Ok(tally_region(state, region, 0, 0, zero_summary)) }
    }

    ## Project only the viewport's statuses in local row-major order.
    ## No terrain payload, map identity, or access decision is included.
    view_region : State, Region -> Try(List(Tile), RegionFailure)
    view_region = |state, region| {
        bounds = state.bounds
        if !valid(bounds) { Err(RegionFailure.State(Failure.InvalidBounds)) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows {
            Err(RegionFailure.State(Failure.InvalidState))
        } else if !valid_viewport(bounds, region) { Err(RegionFailure.InvalidRegion) }
        else {
            Ok(List.map_with_index(List.repeat(Bool.True, region.width * region.height), |_, index| {
                row = region.y + index / region.width
                column = region.x + index % region.width
                List.get(state.tiles, row * bounds.columns + column) ?? Tile.Unseen
            }))
        }
    }

    ViewAddressFailure := [InvalidBounds, InvalidRegion, OutsideViewport].{}

    ## Convert a map cell to the local row-major offset used by view_region.
    ## Geometry only: this does not load tile data or make an access decision.
    view_offset : GridLine.Bounds, Region, GridLine.Cell -> Try(U64, ViewAddressFailure)
    view_offset = |bounds, region, map_cell| {
        if !valid(bounds) { Err(ViewAddressFailure.InvalidBounds) }
        else if !valid_viewport(bounds, region) { Err(ViewAddressFailure.InvalidRegion) }
        else if map_cell.x < region.x or map_cell.y < region.y { Err(ViewAddressFailure.OutsideViewport) }
        else {
            dx = map_cell.x - region.x
            dy = map_cell.y - region.y
            if dx >= region.width or dy >= region.height { Err(ViewAddressFailure.OutsideViewport) }
            else { Ok(dy * region.width + dx) }
        }
    }

    ## Convert a local row-major offset to its map cell.
    view_cell : GridLine.Bounds, Region, U64 -> Try(GridLine.Cell, ViewAddressFailure)
    view_cell = |bounds, region, offset| {
        if !valid(bounds) { Err(ViewAddressFailure.InvalidBounds) }
        else if !valid_viewport(bounds, region) { Err(ViewAddressFailure.InvalidRegion) }
        else if offset >= region.width * region.height { Err(ViewAddressFailure.OutsideViewport) }
        else { Ok({ x: region.x + offset % region.width, y: region.y + offset / region.width }) }
    }

    Change := { cell : GridLine.Cell, tile : Tile }.{}
    DeltaFailure := [InvalidBounds, InvalidState, DifferentBounds, ChangeLimit].{}

    ## Row-major replacement statuses for dirty tiles only. A capped
    ## response is refused as a whole, not truncated.
    changes : State, State, U64 -> Try(List(Change), DeltaFailure)
    changes = |before, after, maximum| {
        bounds = before.bounds
        if !valid(bounds) or !valid(after.bounds) { Err(DeltaFailure.InvalidBounds) }
        else if bounds.columns != after.bounds.columns or bounds.rows != after.bounds.rows {
            Err(DeltaFailure.DifferentBounds)
        } else if List.len(before.tiles) != bounds.columns * bounds.rows
            or List.len(after.tiles) != bounds.columns * bounds.rows { Err(DeltaFailure.InvalidState) }
        else {
            List.fold_with_index(after.tiles, Ok([]), |prior, tile, index| match prior {
                Err(reason) => Err(reason)
                Ok(found) => match List.get(before.tiles, index) {
                    Err(_) => Err(DeltaFailure.InvalidState)
                    Ok(old) => if same_tile(old, tile) { Ok(found) }
                        else if List.len(found) >= maximum { Err(DeltaFailure.ChangeLimit) }
                        else {
                            cell : GridLine.Cell
                            cell = { x: index % bounds.columns, y: index / bounds.columns }
                            change : Change
                            change = { cell, tile }
                            Ok(List.append(found, change))
                        }
                }
            })
        }
    }

    RegionDeltaFailure := [InvalidBounds, InvalidState, DifferentBounds, InvalidRegion, ChangeLimit].{}

    ## Row-major replacements for the requested half-open viewport only.
    ## Changes outside it do not spend the caller's redraw budget.
    changes_region : State, State, Region, U64 -> Try(List(Change), RegionDeltaFailure)
    changes_region = |prior_map, next_map, viewport, maximum| {
        bounds = prior_map.bounds
        if !valid(bounds) or !valid(next_map.bounds) { Err(RegionDeltaFailure.InvalidBounds) }
        else if bounds.columns != next_map.bounds.columns or bounds.rows != next_map.bounds.rows {
            Err(RegionDeltaFailure.DifferentBounds)
        } else if List.len(prior_map.tiles) != bounds.columns * bounds.rows
            or List.len(next_map.tiles) != bounds.columns * bounds.rows { Err(RegionDeltaFailure.InvalidState) }
        else if viewport.width == 0 or viewport.height == 0
            or viewport.x >= bounds.columns or viewport.y >= bounds.rows
            or viewport.width > bounds.columns - viewport.x
            or viewport.height > bounds.rows - viewport.y { Err(RegionDeltaFailure.InvalidRegion) }
        else {
            indices = List.map_with_index(List.repeat(Bool.True, viewport.width * viewport.height), |_, i| i)
            List.fold_until(indices, Ok([]), |acc, local_index| match acc {
                Err(reason) => Break(Err(reason))
                Ok(found) => {
                    cell : GridLine.Cell
                    cell = { x: viewport.x + local_index % viewport.width, y: viewport.y + local_index / viewport.width }
                    index = cell.y * bounds.columns + cell.x
                    match (List.get(prior_map.tiles, index), List.get(next_map.tiles, index)) {
                        (Ok(old), Ok(tile)) => if same_tile(old, tile) { Continue(acc) }
                            else if List.len(found) >= maximum { Break(Err(RegionDeltaFailure.ChangeLimit)) }
                            else { Continue(Ok(List.append(found, { cell, tile }))) }
                        _ => Break(Err(RegionDeltaFailure.InvalidState))
                    }
                }
            })
        }
    }

    ViewChange := { offset : U64, tile : Tile }.{}

    ## Dirty cells as local row-major indices, ready for a view_region buffer.
    ## Keep the same map base and viewport; this is not a synchronization delta.
    view_changes : State, State, Region, U64 -> Try(List(ViewChange), RegionDeltaFailure)
    view_changes = |before, after, viewport, maximum| match changes_region(before, after, viewport, maximum) {
        Err(reason) => Err(reason)
        Ok(found) => Ok(List.map(found, |entry| {
            offset: (entry.cell.y - viewport.y) * viewport.width + (entry.cell.x - viewport.x),
            tile: entry.tile,
        }))
    }

    ApplyFailure := [InvalidBounds, InvalidState, ChangeLimit, Outside, Unordered, Unchanged].{}

    ## Apply a canonical list of status changes to the caller's known
    ## base. Invalid changes do not produce a replacement state.
    apply_changes : State, List(Change), U64 -> Try(State, ApplyFailure)
    apply_changes = |base, update, maximum| {
        bounds = base.bounds
        if !valid(bounds) { Err(ApplyFailure.InvalidBounds) }
        else if List.len(base.tiles) != bounds.columns * bounds.rows { Err(ApplyFailure.InvalidState) }
        else if List.len(update) > maximum or List.len(update) > List.len(base.tiles) { Err(ApplyFailure.ChangeLimit) }
        else {
            indexed = List.fold(update, Ok((0.U64, Dict.empty())), |acc, change| match acc {
                Err(reason) => Err(reason)
                Ok((minimum, edits)) => if !inside(bounds, change.cell) { Err(ApplyFailure.Outside) }
                    else {
                        index = change.cell.y * bounds.columns + change.cell.x
                        if index < minimum { Err(ApplyFailure.Unordered) }
                        else { match List.get(base.tiles, index) {
                            Err(_) => Err(ApplyFailure.InvalidState)
                            Ok(old) => if same_tile(old, change.tile) { Err(ApplyFailure.Unchanged) }
                                else { Ok((index + 1, Dict.insert(edits, index, change.tile))) }
                        } }
                    }
            })
            match indexed {
                Err(reason) => Err(reason)
                Ok((_, edits)) => Ok({
                    bounds, tiles: List.map_with_index(base.tiles, |tile, index| Dict.get(edits, index) ?? tile),
                })
            }
        }
    }

    ApplyRegionFailure := [Apply(ApplyFailure), InvalidRegion, OutsideRegion].{}

    ## Apply a canonical redraw only within an explicit half-open viewport.
    ## The caller must still match the viewport's original base state.
    apply_changes_region : State, List(Change), Region, U64 -> Try(State, ApplyRegionFailure)
    apply_changes_region = |base, update, viewport, maximum| {
        bounds = base.bounds
        if !valid(bounds) { Err(ApplyRegionFailure.Apply(ApplyFailure.InvalidBounds)) }
        else if List.len(base.tiles) != bounds.columns * bounds.rows {
            Err(ApplyRegionFailure.Apply(ApplyFailure.InvalidState))
        } else if viewport.width == 0 or viewport.height == 0
            or viewport.x >= bounds.columns or viewport.y >= bounds.rows
            or viewport.width > bounds.columns - viewport.x
            or viewport.height > bounds.rows - viewport.y { Err(ApplyRegionFailure.InvalidRegion) }
        else if List.len(update) > maximum or List.len(update) > viewport.width * viewport.height {
            Err(ApplyRegionFailure.Apply(ApplyFailure.ChangeLimit))
        } else if List.any(update, |change| change.cell.x < viewport.x
            or change.cell.x >= viewport.x + viewport.width
            or change.cell.y < viewport.y or change.cell.y >= viewport.y + viewport.height) {
            Err(ApplyRegionFailure.OutsideRegion)
        } else { match apply_changes(base, update, maximum) {
            Err(reason) => Err(ApplyRegionFailure.Apply(reason))
            Ok(updated) => Ok(updated)
        } }
    }

    History := { bounds : GridLine.Bounds, explored : List(Bool) }.{}

    ## A durable projection stores exploration, not live sight.
    history : State -> Try(History, Failure)
    history = |state| {
        bounds = state.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else {
            explored = List.map(state.tiles, |tile| match tile {
                Tile.Unseen => Bool.False
                _ => Bool.True
            })
            Ok({ bounds, explored })
        }
    }

    ## Game hosts must observe again after loading before marking any
    ## cell as currently visible. The caller verifies map identity.
    restore_history : History -> Try(State, Failure)
    restore_history = |saved| {
        bounds = saved.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(saved.explored) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else {
            tiles = List.map(saved.explored, |bit| if bit { Tile.Explored } else { Tile.Unseen })
            Ok({ bounds, tiles })
        }
    }

    HistoryFailure := [InvalidBounds, InvalidState, DifferentBounds].{}

    ## Combine already-authorized exploration knowledge. An incoming
    ## history never promotes a tile to current sight.
    merge_history : State, History -> Try(State, HistoryFailure)
    merge_history = |local, incoming| {
        bounds = local.bounds
        if !valid(bounds) or !valid(incoming.bounds) { Err(HistoryFailure.InvalidBounds) }
        else if bounds.columns != incoming.bounds.columns or bounds.rows != incoming.bounds.rows {
            Err(HistoryFailure.DifferentBounds)
        } else if List.len(local.tiles) != bounds.columns * bounds.rows
            or List.len(incoming.explored) != bounds.columns * bounds.rows { Err(HistoryFailure.InvalidState) }
        else {
            tiles = List.map_with_index(local.tiles, |tile, index| match tile {
                Tile.Unseen => if List.get(incoming.explored, index) ?? Bool.False { Tile.Explored } else { Tile.Unseen }
                _ => tile
            })
            Ok({ bounds, tiles })
        }
    }

    at : State, GridLine.Cell -> Try(Tile, Failure)
    at = |state, cell| {
        bounds = state.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else if !inside(bounds, cell) { Err(Failure.Outside) }
        else { match List.get(state.tiles, cell.y * bounds.columns + cell.x) {
            Ok(tile) => Ok(tile)
            Err(_) => Err(Failure.InvalidState)
        } }
    }

    ## Total tiles represented by a summary across all three disjoint states.
    total_tiles : Summary -> U64
    total_tiles = |summary| summary.unseen + summary.explored_only + summary.visible

    ## Tiles that are either currently visible or previously explored.
    known_tiles : Summary -> U64
    known_tiles = |summary| summary.explored_only + summary.visible

    ## Whether every tile in the summary has been seen at least once.
    is_fully_explored : Summary -> Bool
    is_fully_explored = |summary| summary.unseen == 0

    ## Whether no tile in the summary has ever been seen.
    is_unexplored : Summary -> Bool
    is_unexplored = |summary| summary.explored_only == 0 and summary.visible == 0

    ## Whether `cell` is currently visible in `state`.
    is_visible : State, GridLine.Cell -> Try(Bool, Failure)
    is_visible = |state, cell| match at(state, cell) {
        Err(reason) => Err(reason)
        Ok(Tile.Visible) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }

    ## Whether `cell` is either explored or currently visible in `state`.
    is_known : State, GridLine.Cell -> Try(Bool, Failure)
    is_known = |state, cell| match at(state, cell) {
        Err(reason) => Err(reason)
        Ok(Tile.Unseen) => Ok(Bool.False)
        Ok(_) => Ok(Bool.True)
    }

    ## Whether `cell` was previously explored but is not currently visible.
    is_explored_only : State, GridLine.Cell -> Try(Bool, Failure)
    is_explored_only = |state, cell| match at(state, cell) {
        Err(reason) => Err(reason)
        Ok(Tile.Explored) => Ok(Bool.True)
        Ok(_) => Ok(Bool.False)
    }

    ## Demote all currently visible cells to explored while preserving exploration history.
    clear_sight : State -> Try(State, Failure)
    clear_sight = |state| observe(state, [])

    ## Return all currently visible cells in row-major order.
    visible_cells : State -> Try(List(GridLine.Cell), Failure)
    visible_cells = |state| {
        bounds = state.bounds
        if !valid(bounds) { Err(Failure.InvalidBounds) }
        else if List.len(state.tiles) != bounds.columns * bounds.rows { Err(Failure.InvalidState) }
        else {
            Ok(List.fold_with_index(state.tiles, [], |acc, tile, index| match tile {
                Tile.Visible => List.append(acc, { x: index % bounds.columns, y: index / bounds.columns })
                _ => acc
            }))
        }
    }
}

valid : GridLine.Bounds -> Bool
valid = |bounds| bounds.columns > 0 and bounds.rows > 0 and bounds.rows <= 4096 / bounds.columns

inside : GridLine.Bounds, GridLine.Cell -> Bool
inside = |bounds, cell| cell.x < bounds.columns and cell.y < bounds.rows


valid_viewport : GridLine.Bounds, Fog.Region -> Bool
valid_viewport = |bounds, region|
    region.width > 0 and region.height > 0
    and region.x < bounds.columns and region.y < bounds.rows
    and region.width <= bounds.columns - region.x and region.height <= bounds.rows - region.y

same_tile : Fog.Tile, Fog.Tile -> Bool
same_tile = |left, right| match (left, right) {
    (Fog.Tile.Unseen, Fog.Tile.Unseen) | (Fog.Tile.Explored, Fog.Tile.Explored)
        | (Fog.Tile.Visible, Fog.Tile.Visible) => Bool.True
    _ => Bool.False
}

zero_summary : Fog.Summary
zero_summary = { unseen: 0, explored_only: 0, visible: 0 }

tally : Fog.Summary, Fog.Tile -> Fog.Summary
tally = |counts, tile| match tile {
    Fog.Tile.Unseen => { ..counts, unseen: counts.unseen + 1 }
    Fog.Tile.Explored => { ..counts, explored_only: counts.explored_only + 1 }
    Fog.Tile.Visible => { ..counts, visible: counts.visible + 1 }
}

tally_region : Fog.State, Fog.Region, U64, U64, Fog.Summary -> Fog.Summary
tally_region = |state, region, row, column, counts| {
    if row == region.height { counts }
    else {
        index = (region.y + row) * state.bounds.columns + region.x + column
        next = tally(counts, List.get(state.tiles, index) ?? Fog.Tile.Unseen)
        if column + 1 == region.width { tally_region(state, region, row + 1, 0, next) }
        else { tally_region(state, region, row, column + 1, next) }
    }
}

expect {
    bounds : GridLine.Bounds
    bounds = { columns: 2, rows: 2 }
    match Fog.empty(bounds) {
        Err(_) => Bool.False
        Ok(blank) => match Fog.summarize(blank) {
            Err(_) => Bool.False
            Ok(s0) =>
                Fog.total_tiles(s0) == 4
                    and Fog.known_tiles(s0) == 0
                    and Fog.is_unexplored(s0)
                    and !Fog.is_fully_explored(s0)
        }
    }
}

expect {
    bounds : GridLine.Bounds
    bounds = { columns: 2, rows: 1 }
    c0 : GridLine.Cell
    c0 = { x: 0, y: 0 }
    c1 : GridLine.Cell
    c1 = { x: 1, y: 0 }
    match Fog.empty(bounds) {
        Err(_) => Bool.False
        Ok(blank) => match Fog.observe(blank, [c0]) {
            Err(_) => Bool.False
            Ok(step1) => match Fog.observe(step1, [c1]) {
                Err(_) => Bool.False
                Ok(step2) => match Fog.summarize(step2) {
                    Err(_) => Bool.False
                    Ok(summary) =>
                        Fog.is_fully_explored(summary)
                            and Fog.known_tiles(summary) == 2
                            and match (Fog.is_visible(step2, c0), Fog.is_known(step2, c0), Fog.is_visible(step2, c1)) {
                                (Ok(Bool.False), Ok(Bool.True), Ok(Bool.True)) => Bool.True
                                _ => Bool.False
                            }
                }
            }
        }
    }
}

expect {
    bounds : GridLine.Bounds
    bounds = { columns: 2, rows: 1 }
    c0 : GridLine.Cell
    c0 = { x: 0, y: 0 }
    c1 : GridLine.Cell
    c1 = { x: 1, y: 0 }
    match Fog.empty(bounds) {
        Err(_) => Bool.False
        Ok(blank) => match Fog.observe(blank, [c0]) {
            Err(_) => Bool.False
            Ok(seen) => {
                vis_ok = match Fog.visible_cells(seen) {
                    Ok(cells) => List.len(cells) == 1
                    Err(_) => Bool.False
                }
                clear_ok = match Fog.clear_sight(seen) {
                    Err(_) => Bool.False
                    Ok(cleared) =>
                        match (Fog.is_explored_only(cleared, c0), Fog.is_explored_only(cleared, c1), Fog.visible_cells(cleared)) {
                            (Ok(Bool.True), Ok(Bool.False), Ok(cells)) => List.is_empty(cells)
                            _ => Bool.False
                        }
                }
                vis_ok and clear_ok
            }
        }
    }
}
