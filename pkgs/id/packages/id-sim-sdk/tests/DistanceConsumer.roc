import sim.BitBoard

DistanceConsumer := {}.{}

bits : List(U64) -> BitBoard
bits = |slots| List.fold(slots, BitBoard.empty, |board, at| BitBoard.insert(board, at) ?? board)

distance : BitBoard, BitBoard, BitBoard, U64 -> Bool
distance = |src, dst, grid, expected| match BitBoard.shortest_steps(src, dst, grid) {
    Ok(n) => n == expected
    Err(_) => Bool.False
}

missing : BitBoard, BitBoard, BitBoard -> Bool
missing = |src, dst, grid| match BitBoard.shortest_steps(src, dst, grid) {
    Err(Unreachable) => Bool.True
    Ok(_) => Bool.False
}

all = BitBoard.from_mask(18446744073709551615.U64)

## Every corner-to-target distance is independently the sum of its axes.
expect {
    targets = List.map_with_index(List.repeat(0.U8, 64), |_, idx| idx)
    List.all(targets, |idx| distance(bits([0]), bits([idx]), all, idx / 8 + idx % 8))
}

expect {
    corridor = bits([0, 1, 2, 10, 18, 17, 16, 24])
    distance(bits([0]), bits([24]), corridor, 7) and
    distance(bits([0, 18]), bits([24]), corridor, 3) and
    distance(bits([0]), bits([24, 2]), corridor, 2) and
    missing(bits([0]), bits([24]), bits([0, 1, 2, 18, 17, 16, 24]))
}

expect {
    distance(bits([8]), bits([8, 9]), all, 0) and
    missing(bits([7]), bits([8]), bits([7, 8])) and
    missing(bits([8]), bits([8]), bits([9])) and
    missing(bits([8]), BitBoard.empty, all)
}
