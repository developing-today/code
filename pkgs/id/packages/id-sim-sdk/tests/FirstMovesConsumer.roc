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
