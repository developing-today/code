import sim.BitBoard

FirstMovesConsumer := {}.{}

bits : List(U64) -> BitBoard
bits = |slots| List.fold(slots, BitBoard.empty, |board, at| BitBoard.insert(board, at) ?? board)

open_board = BitBoard.from_mask(18446744073709551615.U64)

moves_are : U64, List(U64), BitBoard, List(U64) -> Bool
moves_are = |at, targets, passable, expected| match BitBoard.shortest_first_moves(at, bits(targets), passable) {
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
