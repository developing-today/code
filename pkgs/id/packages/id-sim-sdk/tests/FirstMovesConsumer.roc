import sim.BitBoard

FirstMovesConsumer := {}.{}

bits : List(U64) -> BitBoard
bits = |slots| List.fold(slots, BitBoard.empty, |board, at| BitBoard.insert(board, at) ?? board)

open_board = BitBoard.from_mask(18446744073709551615.U64)

moves_are : U64, List(U64), BitBoard, List(U64) -> Bool
moves_are = |at, goals, passable, expected| match BitBoard.shortest_first_moves(at, bits(goals), passable) {
    Ok(moves) => BitBoard.to_mask(moves) == BitBoard.to_mask(bits(expected))
    Err(_) => Bool.False
}

expect moves_are(9, [18], open_board, [10, 17])
expect moves_are(9, [18], bits([9, 10, 18]), [10])
expect moves_are(9, [10, 26], open_board, [10])
expect moves_are(9, [9, 10], open_board, [])

expect match BitBoard.shortest_first_moves(7, bits([8]), bits([7, 8])) {
    Err(Unreachable) => Bool.True
    _ => Bool.False
}

expect match BitBoard.shortest_first_moves(64, bits([0]), open_board) {
    Err(Outside) => Bool.True
    _ => Bool.False
}

expect {
    blocked_start = match BitBoard.shortest_first_moves(9, bits([10]), bits([10])) {
        Err(Unreachable) => Bool.True
        _ => Bool.False
    }
    blocked_goal = match BitBoard.shortest_first_moves(9, bits([10]), bits([9])) {
        Err(Unreachable) => Bool.True
        _ => Bool.False
    }
    blocked_start and blocked_goal
}

route_is : U64, List(U64), BitBoard, U64, List(U64) -> Bool
route_is = |at, goals, passable, expected_steps, expected_moves| match BitBoard.shortest_route(at, bits(goals), passable) {
    Err(_) => Bool.False
    Ok(route) =>
        route.steps == expected_steps and BitBoard.to_mask(route.first_moves) == BitBoard.to_mask(bits(expected_moves))
}

expect route_is(9, [18], open_board, 2, [10, 17])
expect route_is(9, [25], bits([9, 8, 16, 24, 25]), 4, [8])
expect route_is(9, [10, 26], open_board, 1, [10])
expect route_is(9, [9, 10], open_board, 0, [])

expect match (
    BitBoard.shortest_route(7, bits([8]), bits([7, 8])),
    BitBoard.shortest_route(64, bits([0]), open_board),
) {
    (Err(Unreachable), Err(Outside)) => Bool.True
    _ => Bool.False
}

expect {
    axes = [0.U64, 1, 2, 3, 4, 5, 6, 7]
    positions = List.fold(axes, [], |acc, row| List.concat(acc, List.map(axes, |column| row * 8 + column)))
    List.all(positions, |at| {
        expected = List.keep_if(positions, |candidate| {
            x0 = at % 8
            y0 = at / 8
            x1 = candidate % 8
            y1 = candidate / 8
            at != candidate and x0 <= x1 + 1 and x1 <= x0 + 1 and y0 <= y1 + 1 and y1 <= y0 + 1
        })
        found = BitBoard.neighbors_eight(bits([at]))
        BitBoard.to_mask(found) == BitBoard.to_mask(bits(expected))
    })
}

expect {
    diagonal = BitBoard.neighbors_eight(bits([0, 63]))
    BitBoard.to_mask(diagonal) == BitBoard.to_mask(bits([1, 8, 9, 54, 55, 62]))
        and BitBoard.to_mask(BitBoard.neighbors(bits([0, 63]))) == BitBoard.to_mask(bits([1, 8, 55, 62]))
}

expect match (
    BitBoard.shortest_path(9, bits([18]), open_board, 3),
    BitBoard.shortest_path(9, bits([25]), bits([9, 8, 16, 24, 25]), 5),
    BitBoard.shortest_path(9, bits([10, 17]), open_board, 2),
    BitBoard.shortest_path(9, bits([9]), open_board, 1),
) {
    (Ok(tied), Ok(detour), Ok(target_tie), Ok(already)) =>
        tied == [9, 10, 18] and detour == [9, 8, 16, 24, 25] and target_tie == [9, 10] and already == [9]
    _ => Bool.False
}

expect match (
    BitBoard.shortest_path(9, bits([18]), open_board, 2),
    BitBoard.shortest_path(7, bits([8]), bits([7, 8]), 64),
    BitBoard.shortest_path(9, bits([10]), bits([10]), 64),
    BitBoard.shortest_path(64, bits([0]), open_board, 64),
    BitBoard.shortest_path(9, bits([9]), open_board, 0),
) {
    (Err(BitBoard.PathFailure.OverBudget), Err(BitBoard.PathFailure.Unreachable), Err(BitBoard.PathFailure.Unreachable),
        Err(BitBoard.PathFailure.Outside), Err(BitBoard.PathFailure.OverBudget)) => Bool.True
    _ => Bool.False
}

expect {
    all_starts = List.map_with_index(List.repeat(Bool.True, 64), |_, slot_id| slot_id)
    List.all(all_starts, |source| match BitBoard.shortest_path(source, bits([63]), open_board, 15) {
        Ok(path) => List.len(path) == (7 - source % 8) + (7 - source / 8) + 1
            and (List.get(path, 0) ?? 64) == source
            and (List.get(path, List.len(path) - 1) ?? 64) == 63
        _ => Bool.False
    })
}

cardinal_edge : U64, U64 -> Bool
cardinal_edge = |from_slot, to_slot| {
    fx = from_slot % 8
    fy = from_slot / 8
    tx = to_slot % 8
    ty = to_slot / 8
    (fx == tx and (fy + 1 == ty or ty + 1 == fy))
        or (fy == ty and (fx + 1 == tx or tx + 1 == fx))
}

expect {
    obstacle_slots = List.map_with_index(List.repeat(Bool.True, 64), |_, s| s)
    obstacle_patterns = List.map_with_index(List.repeat(Bool.True, 16), |_, pattern_id|
        bits(List.keep_if(obstacle_slots, |cell_id| cell_id == 0 or cell_id == 63
            or ((cell_id * 13 + (cell_id / 8) * pattern_id + pattern_id * 3) % 17) >= 4)))
    oracle_goals = bits([0, 63])
    List.all(obstacle_patterns, |terrain| List.all(obstacle_slots, |origin|
        match (BitBoard.shortest_steps(bits([origin]), oracle_goals, terrain), BitBoard.shortest_path(origin, oracle_goals, terrain, 64)) {
            (Err(Unreachable), Err(BitBoard.PathFailure.Unreachable)) => Bool.True
            (Ok(distance), Ok(path)) => {
                valid_slots = List.all(path, |s| BitBoard.contains(terrain, s) ?? Bool.False)
                steps = List.map_with_index(List.take_first(path, distance), |s, step_index| {
                    next_slot = List.get(path, step_index + 1) ?? 64
                    match BitBoard.shortest_first_moves(s, oracle_goals, terrain) {
                        Ok(moves) => cardinal_edge(s, next_slot) and (BitBoard.contains(moves, next_slot) ?? Bool.False)
                            and !List.any(List.take_first(obstacle_slots, next_slot), |earlier|
                                BitBoard.contains(moves, earlier) ?? Bool.False)
                        _ => Bool.False
                    }
                })
                refused = match BitBoard.shortest_path(origin, oracle_goals, terrain, distance) {
                    Err(BitBoard.PathFailure.OverBudget) => Bool.True
                    _ => Bool.False
                }
                List.len(path) == distance + 1 and (List.get(path, 0) ?? 64) == origin
                    and (BitBoard.contains(oracle_goals, List.get(path, distance) ?? 64) ?? Bool.False)
                    and valid_slots and List.all(steps, |is_step| is_step) and refused
            }
            _ => Bool.False
        }
    ))
}
