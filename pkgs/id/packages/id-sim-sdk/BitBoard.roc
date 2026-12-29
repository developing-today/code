## Fixed 8x8 occupancy encoded as one U64. Bit y*8+x is cell (x,y).
BitBoard := { mask : U64 }.{
    Direction := [North, East, South, West].{}

    empty : BitBoard
    empty = { mask: 0 }

    from_mask : U64 -> BitBoard
    from_mask = |bits| { mask: bits }

    to_mask : BitBoard -> U64
    to_mask = |board| board.mask

    ## Return the row-major slot only for a valid cell.
    slot : U64, U64 -> Try(U64, [Outside])
    slot = |x, y| if x < 8 and y < 8 { Ok(y * 8 + x) } else { Err(Outside) }

    contains : BitBoard, U64 -> Try(Bool, [Outside])
    contains = |board, at| match bit_at(at) {
        Err(Outside) => Err(Outside)
        Ok(bit) => Ok(U64.bitwise_and(board.mask, bit) != 0)
    }

    insert : BitBoard, U64 -> Try(BitBoard, [Outside])
    insert = |board, at| match bit_at(at) {
        Err(Outside) => Err(Outside)
        Ok(bit) => Ok({ mask: U64.bitwise_or(board.mask, bit) })
    }

    remove : BitBoard, U64 -> Try(BitBoard, [Outside])
    remove = |board, at| match bit_at(at) {
        Err(Outside) => Err(Outside)
        Ok(bit) => Ok({ mask: U64.bitwise_and(board.mask, U64.bitwise_not(bit)) })
    }

    toggle : BitBoard, U64 -> Try(BitBoard, [Outside])
    toggle = |board, at| match bit_at(at) {
        Err(Outside) => Err(Outside)
        Ok(bit) => Ok({ mask: U64.bitwise_xor(board.mask, bit) })
    }

    union : BitBoard, BitBoard -> BitBoard
    union = |left, right| { mask: U64.bitwise_or(left.mask, right.mask) }

    intersect : BitBoard, BitBoard -> BitBoard
    intersect = |left, right| { mask: U64.bitwise_and(left.mask, right.mask) }

    difference : BitBoard, BitBoard -> BitBoard
    difference = |left, right| { mask: U64.bitwise_and(left.mask, U64.bitwise_not(right.mask)) }

    is_empty : BitBoard -> Bool
    is_empty = |board| board.mask == 0

    symmetric_difference : BitBoard, BitBoard -> BitBoard
    symmetric_difference = |left, right| { mask: U64.bitwise_xor(left.mask, right.mask) }

    ## True when every occupied cell in left is also occupied in right.
    is_subset : BitBoard, BitBoard -> Bool
    is_subset = |left, right| U64.bitwise_and(left.mask, U64.bitwise_not(right.mask)) == 0

    ## True when left and right share at least one occupied cell.
    overlaps : BitBoard, BitBoard -> Bool
    overlaps = |left, right| U64.bitwise_and(left.mask, right.mask) != 0

    ## Return all occupied slot indices (0..63) in ascending row-major order.
    to_slots : BitBoard -> List(U64)
    to_slots = |board| collect_slots(board.mask, 0, [])

    collect_slots : U64, U64, List(U64) -> List(U64)
    collect_slots = |remaining, index, acc| {
        if remaining == 0 { acc }
        else {
            next_acc = if U64.bitwise_and(remaining, 1) == 0 { acc } else { List.append(acc, index) }
            collect_slots(U64.shr_zf_wrap(remaining, 1), index + 1, next_acc)
        }
    }

    count : BitBoard -> U64
    count = |board| population(board.mask, 0)

    Bounds := { left : U64, top : U64, right : U64, bottom : U64 }.{}

    ## Smallest inclusive axis-aligned box of occupied cells.
    occupied_bounds : BitBoard -> Try(Bounds, [Empty])
    occupied_bounds = |board| {
        if board.mask == 0 { Err(Empty) }
        else { Ok(scan_bounds(board.mask, 0, { left: 7, top: 7, right: 0, bottom: 0 })) }
    }

    scan_bounds : U64, U64, Bounds -> Bounds
    scan_bounds = |mask, i, box| {
        if i >= 8 { box }
        else {
            row = U64.shl_wrap(0xff, U64.to_u8_wrap(i * 8))
            col = U64.shl_wrap(0x0101010101010101, U64.to_u8_wrap(i))
            has_row = U64.bitwise_and(mask, row) != 0
            has_col = U64.bitwise_and(mask, col) != 0
            scan_bounds(mask, i + 1, {
                left: if has_col and i < box.left { i } else { box.left },
                top: if has_row and i < box.top { i } else { box.top },
                right: if has_col { i } else { box.right },
                bottom: if has_row { i } else { box.bottom },
            })
        }
    }

    ## Clockwise quarter-turn with y increasing down the board.
    rotate_clockwise : BitBoard -> BitBoard
    rotate_clockwise = |board| { mask: remap(board.mask, 0, 0, |x, y| x * 8 + (7 - y)) }

    ## Counter-clockwise quarter-turn with y increasing down the board.
    rotate_counter_clockwise : BitBoard -> BitBoard
    rotate_counter_clockwise = |board| { mask: remap(board.mask, 0, 0, |x, y| (7 - x) * 8 + y) }

    ## Reflect left/right within each row; top and bottom do not move.
    mirror_columns : BitBoard -> BitBoard
    mirror_columns = |board| { mask: remap(board.mask, 0, 0, |x, y| y * 8 + (7 - x)) }

    ## Reflect top/bottom within each column; left and right do not move.
    mirror_rows : BitBoard -> BitBoard
    mirror_rows = |board| { mask: remap(board.mask, 0, 0, |x, y| (7 - y) * 8 + x) }

    remap : U64, U64, U64, (U64, U64 -> U64) -> U64
    remap = |remaining, index, output, destination| {
        if remaining == 0 { output }
        else {
            mapped = if U64.bitwise_and(remaining, 1) == 0 { output }
            else {
                next = destination(index % 8, index / 8)
                U64.bitwise_or(output, U64.shl_wrap(1, U64.to_u8_wrap(next)))
            }
            remap(U64.shr_zf_wrap(remaining, 1), index + 1, mapped, destination)
        }
    }

    ## Shift all occupied cells once, dropping cells that leave the board.
    ## Horizontal shifts never carry a cell into the next or previous row.
    step : BitBoard, Direction -> BitBoard
    step = |board, direction| {
        moved = match direction {
            Direction.North => U64.shr_zf_wrap(board.mask, 8)
            Direction.East => U64.shl_wrap(U64.bitwise_and(board.mask, 0x7f7f7f7f7f7f7f7f), 1)
            Direction.South => U64.shl_wrap(board.mask, 8)
            Direction.West => U64.shr_zf_wrap(U64.bitwise_and(board.mask, 0xfefefefefefefefe), 1)
        }
        { mask: moved }
    }

    ## Cells adjacent cardinally to any occupied cell. Can include an
    ## occupied cell if it is adjacent to a different occupied cell.
    neighbors : BitBoard -> BitBoard
    neighbors = |board| union(
        union(step(board, Direction.North), step(board, Direction.East)),
        union(step(board, Direction.South), step(board, Direction.West)),
    )

    ## The four cardinal and four diagonal neighbor cells. Uses the
    ## same no-wrap boundaries as step. Does not enforce obstacle or
    ## corner-cutting rules; the existing searches remain cardinal.
    neighbors_eight : BitBoard -> BitBoard
    neighbors_eight = |board| {
        horizontal = union(step(board, Direction.East), step(board, Direction.West))
        union(neighbors(board), union(step(horizontal, Direction.North), step(horizontal, Direction.South)))
    }

    ## Every passable cell within the supplied number of cardinal moves
    ## from a passable seed (including the seeds at distance zero).
    ## The search stops when no new cell is found, so even U64.max cannot
    ## cause more than 64 board expansions. Blocked seeds are ignored.
    reachable_within : BitBoard, BitBoard, U64 -> BitBoard
    reachable_within = |seeds, passable, moves| {
        start = intersect(seeds, passable)
        expand(start, start, passable, moves)
    }

    ## First cardinal distance from any passable seed to any passable target.
    ## A seed overlapping a passable target has distance zero. No wrap.
    shortest_steps : BitBoard, BitBoard, BitBoard -> Try(U64, [Unreachable])
    shortest_steps = |seeds, destinations, passable| {
        match shortest_goals(seeds, destinations, passable) {
            Ok(hit) => Ok(hit.steps)
            Err(Unreachable) => Err(Unreachable)
        }
    }

    ## Return the distance and all passable destinations at that distance.
    ## Blocked seeds and goals are ignored. Equal nearest goals stay tied.
    shortest_goals : BitBoard, BitBoard, BitBoard -> Try({ steps : U64, cells : BitBoard }, [Unreachable])
    shortest_goals = |seeds, destinations, passable| {
        start = intersect(seeds, passable)
        goal = intersect(destinations, passable)
        if goal.mask == 0 { Err(Unreachable) }
        else { first_hit(start, start, goal, passable, 0) }
    }

    ## Return every passable cardinal first move on a shortest route to
    ## any passable destination. If already at a goal, no move is needed.
    ## Reverse search admits every tie without picking a direction for the caller.
    shortest_first_moves : U64, BitBoard, BitBoard -> Try(BitBoard, [Outside, Unreachable])
    shortest_first_moves = |at, destinations, passable| match shortest_route(at, destinations, passable) {
        Err(Outside) => Err(Outside)
        Err(Unreachable) => Err(Unreachable)
        Ok(route) => Ok(route.first_moves)
    }

    ## Distance and every optimal first move from one reverse search.
    ## At a passable goal, distance is zero and the move mask is empty.
    shortest_route : U64, BitBoard, BitBoard -> Try({ steps : U64, first_moves : BitBoard }, [Outside, Unreachable])
    shortest_route = |at, destinations, passable| match insert(empty, at) {
        Err(Outside) => Err(Outside)
        Ok(start) => {
            goal = intersect(destinations, passable)
            if (intersect(start, passable)).mask == 0 or goal.mask == 0 {
                Err(Unreachable)
            } else if (intersect(start, goal)).mask != 0 {
                Ok({ steps: 0, first_moves: empty })
            } else {
                candidates = intersect(neighbors(start), passable)
                match first_hit(goal, goal, candidates, passable, 0) {
                    Ok(hit) => Ok({ steps: hit.steps + 1, first_moves: hit.cells })
                    Err(Unreachable) => Err(Unreachable)
                }
            }
        }
    }

    PathFailure := [Outside, Unreachable, OverBudget].{}

    ## One shortest cardinal route, including both endpoints and choosing
    ## the lowest row-major slot at each tie. No partial path on refusal.
    shortest_path : U64, BitBoard, BitBoard, U64 -> Try(List(U64), PathFailure)
    shortest_path = |at, destinations, passable, max_cells| match insert(empty, at) {
        Err(_) => Err(PathFailure.Outside)
        Ok(start) => {
            goals = intersect(destinations, passable)
            if (intersect(start, passable)).mask == 0 or goals.mask == 0 { Err(PathFailure.Unreachable) }
            else { match path_layers(start, passable, goals, goals, []) {
                Err(reason) => Err(reason)
                Ok(layers) => if List.len(layers) + 1 > max_cells { Err(PathFailure.OverBudget) }
                    else { walk_path(start, layers, [at]) }
            } }
        }
    }

    path_layers : BitBoard, BitBoard, BitBoard, BitBoard, List(BitBoard) -> Try(List(BitBoard), PathFailure)
    path_layers = |start, passable, frontier, seen, nearer| {
        if frontier.mask == 0 { Err(PathFailure.Unreachable) }
        else if (intersect(frontier, start)).mask != 0 { Ok(nearer) }
        else {
            next = unseen_neighbors(frontier, passable, seen)
            path_layers(start, passable, next, union(seen, next), List.concat([frontier], nearer))
        }
    }

    walk_path : BitBoard, List(BitBoard), List(U64) -> Try(List(U64), PathFailure)
    walk_path = |current, layers, path| match List.get(layers, 0) {
        Err(_) => Ok(path)
        Ok(layer) => match first_path_slot((intersect(neighbors(current), layer)).mask, 0) {
            Err(reason) => Err(reason)
            Ok(next) => match insert(empty, next) {
                Err(_) => Err(PathFailure.Unreachable)
                Ok(point) => walk_path(point, List.drop_first(layers, 1), List.append(path, next))
            }
        }
    }

    first_path_slot : U64, U64 -> Try(U64, PathFailure)
    first_path_slot = |mask, offset| {
        if mask == 0 { Err(PathFailure.Unreachable) }
        else if U64.bitwise_and(mask, 1) != 0 { Ok(offset) }
        else { first_path_slot(U64.shr_zf_wrap(mask, 1), offset + 1) }
    }

    first_hit : BitBoard, BitBoard, BitBoard, BitBoard, U64 -> Try({ steps : U64, cells : BitBoard }, [Unreachable])
    first_hit = |seen, frontier, goal, passable, steps| {
        hits = intersect(frontier, goal)
        if frontier.mask == 0 {
            Err(Unreachable)
        } else if hits.mask != 0 {
            Ok({ steps, cells: hits })
        } else {
            next = unseen_neighbors(frontier, passable, seen)
            first_hit(union(seen, next), next, goal, passable, steps + 1)
        }
    }

    unseen_neighbors : BitBoard, BitBoard, BitBoard -> BitBoard
    unseen_neighbors = |frontier, passable, seen|
        difference(intersect(neighbors(frontier), passable), seen)

    expand : BitBoard, BitBoard, BitBoard, U64 -> BitBoard
    expand = |seen, frontier, passable, remaining| {
        if remaining == 0 or frontier.mask == 0 {
            seen
        } else {
            next = unseen_neighbors(frontier, passable, seen)
            expand(union(seen, next), next, passable, remaining - 1)
        }
    }

    bit_at : U64 -> Try(U64, [Outside])
    bit_at = |at| {
        # A wrapping integer shift alone would alias slot 64 to slot 0.
        if at < 64 { Ok(U64.shl_wrap(1, U64.to_u8_wrap(at))) } else { Err(Outside) }
    }

    population : U64, U64 -> U64
    population = |remaining, total|
        if remaining == 0 { total }
        else { population(U64.bitwise_and(remaining, remaining - 1), total + 1) }
}
