import sim.BitBoard

Consumer := {}.{}

mask_is = |result, expected| match result {
    Ok(board) => BitBoard.to_mask(board) == expected
    Err(_) => Bool.False
}

outside = |result| match result {
    Err(Outside) => Bool.True
    _ => Bool.False
}

expect BitBoard.slot(0, 0) == Ok(0) and BitBoard.slot(7, 7) == Ok(63) and
    BitBoard.slot(8, 0) == Err(Outside) and BitBoard.slot(0, 18446744073709551615) == Err(Outside)

expect BitBoard.to_mask(BitBoard.empty) == 0 and BitBoard.count(BitBoard.empty) == 0 and
    BitBoard.count(BitBoard.from_mask(18446744073709551615)) == 64

expect mask_is(BitBoard.insert(BitBoard.empty, 63), 0x8000000000000000) and
    BitBoard.contains(BitBoard.from_mask(0x8000000000000001), 63) == Ok(Bool.True) and
    BitBoard.contains(BitBoard.from_mask(0x8000000000000001), 62) == Ok(Bool.False)

expect outside(BitBoard.insert(BitBoard.empty, 64)) and
    outside(BitBoard.remove(BitBoard.empty, 65)) and
    outside(BitBoard.toggle(BitBoard.empty, 18446744073709551615)) and
    BitBoard.contains(BitBoard.empty, 64) == Err(Outside)

expect mask_is(BitBoard.insert(BitBoard.from_mask(5), 2), 5) and
    mask_is(BitBoard.remove(BitBoard.from_mask(5), 1), 5) and
    mask_is(BitBoard.remove(BitBoard.from_mask(5), 2), 1) and
    mask_is(BitBoard.toggle(BitBoard.from_mask(5), 2), 1) and
    mask_is(BitBoard.toggle(BitBoard.from_mask(5), 1), 7)

expect {
    first = BitBoard.from_mask(0x8000000000000005)
    second = BitBoard.from_mask(0x8000000000000006)
    BitBoard.to_mask(BitBoard.union(first, second)) == 0x8000000000000007 and
        BitBoard.to_mask(BitBoard.intersect(first, second)) == 0x8000000000000004 and
        BitBoard.to_mask(BitBoard.difference(first, second)) == 1 and
        BitBoard.count(BitBoard.union(first, second)) == 4
}

expect BitBoard.to_mask(BitBoard.step(BitBoard.from_mask(0x8181), BitBoard.Direction.East)) == 0x0202 and
    BitBoard.to_mask(BitBoard.step(BitBoard.from_mask(0x8181), BitBoard.Direction.West)) == 0x4040

expect BitBoard.to_mask(BitBoard.step(BitBoard.from_mask(0x0100000000000001), BitBoard.Direction.North)) == 0x0001000000000000 and
    BitBoard.to_mask(BitBoard.step(BitBoard.from_mask(0x0100000000000001), BitBoard.Direction.South)) == 0x0100

expect BitBoard.to_mask(BitBoard.neighbors(BitBoard.from_mask(1))) == 0x0102 and
    BitBoard.to_mask(BitBoard.neighbors(BitBoard.from_mask(3))) == 0x0307

board_from_slots : List(U64) -> BitBoard
board_from_slots = |cells| List.fold(cells, BitBoard.empty, |board, index| BitBoard.insert(board, index) ?? board)

near : U64, U64 -> Bool
near = |left, right| {
    lx = left % 8
    ly = left / 8
    rx = right % 8
    ry = right / 8
    dx = if lx < rx { rx - lx } else { lx - rx }
    dy = if ly < ry { ry - ly } else { ly - ry }
    dx + dy == 1
}

model : List(U64), List(U64), U64 -> List(U64)
model = |seeds, open, moves| {
    initial = List.keep_if(seeds, |seed| List.any(open, |at| at == seed))
    List.fold(List.repeat(0.U8, moves), initial, |seen, _|
        List.keep_if(open, |cell| List.any(seen, |existing| existing == cell or near(existing, cell)))
    )
}

matches_model : List(U64), List(U64), U64 -> Bool
matches_model = |seeds, open, moves| {
    got = BitBoard.reachable_within(board_from_slots(seeds), board_from_slots(open), moves)
    expected = board_from_slots(model(seeds, open, moves))
    BitBoard.to_mask(got) == BitBoard.to_mask(expected)
}

expect {
    open = [0, 7, 8, 9, 10, 15, 16, 17, 18, 19, 23, 27, 31, 35, 39, 47, 55, 63]
    List.all([0, 1, 2, 5, 14], |depth| matches_model([0, 7, 62], open, depth))
}

expect {
    all = List.map_with_index(List.repeat(0.U8, 64), |_, i| i)
    List.all([0, 1, 2, 3, 7, 14], |depth| matches_model([7, 56], all, depth))
}

expect BitBoard.count(BitBoard.reachable_within(board_from_slots([0]), BitBoard.from_mask(18446744073709551615), 18446744073709551615)) == 64

expect BitBoard.to_mask(BitBoard.reachable_within(board_from_slots([7]), board_from_slots([7, 8]), 5)) == 128

expect BitBoard.to_mask(BitBoard.reachable_within(board_from_slots([7]), board_from_slots([8]), 5)) == 0

goal_hit = |starts, goals, passable, distance, tied| match BitBoard.shortest_goals(BitBoard.from_mask(starts), BitBoard.from_mask(goals), BitBoard.from_mask(passable)) {
    Ok(hit) => hit.steps == distance and BitBoard.to_mask(hit.cells) == tied
    Err(_) => Bool.False
}

expect goal_hit(0x200, 0x8000000000000500, 0xffffffffffffffff, 1, 0x500)
expect goal_hit(0x200, 0x8000000000000500, 0xfffffffffffffbff, 1, 0x100)
expect goal_hit(0x8000000000000001, 0x4000000000000002, 0xffffffffffffffff, 1, 0x4000000000000002)
expect goal_hit(0x8000000000000001, 3, 3, 0, 1)
expect match BitBoard.shortest_goals(BitBoard.from_mask(0x80), BitBoard.from_mask(0x100), BitBoard.from_mask(0x180)) {
    Err(Unreachable) => Bool.True
    Ok(_) => Bool.False
}

expect {
    slots = List.map_with_index(List.repeat(0.U64, 64), |_, i| i)
    List.all(slots, |i| {
        board = BitBoard.insert(BitBoard.empty, i) ?? crash "fixture slot present"
        rotated = BitBoard.rotate_clockwise(board)
        mirrored = BitBoard.mirror_columns(board)
        BitBoard.count(rotated) == 1 and BitBoard.count(mirrored) == 1 and
            BitBoard.contains(rotated, (i % 8) * 8 + 7 - i / 8) == Ok(Bool.True) and
            BitBoard.contains(mirrored, i + 7 - 2 * (i % 8)) == Ok(Bool.True)
    })
}

expect {
    samples = [0.U64, 1, 0x0000000000000103, 0x8001020000020001, 0xffffffffffffffff]
    List.all(samples, |mask| {
        a = BitBoard.from_mask(mask)
        b = BitBoard.rotate_clockwise(a)
        c = BitBoard.rotate_clockwise(b)
        d = BitBoard.rotate_clockwise(c)
        m = BitBoard.mirror_columns(a)
        BitBoard.to_mask(BitBoard.rotate_clockwise(d)) == mask and
            BitBoard.to_mask(BitBoard.mirror_columns(m)) == mask and
            BitBoard.count(b) == BitBoard.count(a) and BitBoard.count(m) == BitBoard.count(a)
    })
}

expect {
    corner = BitBoard.from_mask(0x0000000000000103)
    BitBoard.to_mask(BitBoard.rotate_clockwise(corner)) == 0x80c0 and
        BitBoard.to_mask(BitBoard.mirror_columns(corner)) == 0x80c0
}

symmetry_neighbors_hold : BitBoard.BitBoard -> Bool
symmetry_neighbors_hold = |board| {
    rotated = BitBoard.rotate_clockwise(board)
    mirrored = BitBoard.mirror_columns(board)
    BitBoard.to_mask(BitBoard.neighbors(rotated)) == BitBoard.to_mask(BitBoard.rotate_clockwise(BitBoard.neighbors(board))) and
        BitBoard.to_mask(BitBoard.neighbors_eight(rotated)) == BitBoard.to_mask(BitBoard.rotate_clockwise(BitBoard.neighbors_eight(board))) and
        BitBoard.to_mask(BitBoard.neighbors(mirrored)) == BitBoard.to_mask(BitBoard.mirror_columns(BitBoard.neighbors(board))) and
        BitBoard.to_mask(BitBoard.neighbors_eight(mirrored)) == BitBoard.to_mask(BitBoard.mirror_columns(BitBoard.neighbors_eight(board))) and
        BitBoard.to_mask(BitBoard.step(rotated, BitBoard.Direction.South)) == BitBoard.to_mask(BitBoard.rotate_clockwise(BitBoard.step(board, BitBoard.Direction.East))) and
        BitBoard.to_mask(BitBoard.step(mirrored, BitBoard.Direction.West)) == BitBoard.to_mask(BitBoard.mirror_columns(BitBoard.step(board, BitBoard.Direction.East)))
}

expect {
    singles = List.map_with_index(List.repeat(0.U64, 64), |_, i| U64.shl_wrap(1, U64.to_u8_wrap(i)))
    patterns = [0.U64, 0x8001020000020001, 0x0000ff00ff000000, 0x55aa55aa55aa55aa, 0xffffffffffffffff]
    List.all(List.concat(singles, patterns), |mask| symmetry_neighbors_hold(BitBoard.from_mask(mask)))
}

bounds_are : BitBoard.BitBoard, (U64, U64, U64, U64) -> Bool
bounds_are = |board, expected| match BitBoard.occupied_bounds(board) {
    Ok(box) => (box.left, box.top, box.right, box.bottom) == expected
    Err(_) => Bool.False
}

expect match BitBoard.occupied_bounds(BitBoard.empty) {
    Err(Empty) => bounds_are(BitBoard.from_mask(0xffffffffffffffff), (0, 0, 7, 7))
    _ => Bool.False
}

expect {
    slots = List.map_with_index(List.repeat(0.U64, 64), |_, i| i)
    List.all(slots, |i| {
        board = BitBoard.from_mask(U64.shl_wrap(1, U64.to_u8_wrap(i)))
        x = i % 8
        y = i / 8
        bounds_are(board, (x, y, x, y))
    })
}

expect {
    # Occupied cells (2,1), (3,4), and (5,6).
    board = BitBoard.from_mask(0x0020000800000400)
    bounds_are(board, (2, 1, 5, 6)) and
        bounds_are(BitBoard.rotate_clockwise(board), (1, 2, 6, 5)) and
        bounds_are(BitBoard.mirror_columns(board), (2, 1, 5, 6))
}
