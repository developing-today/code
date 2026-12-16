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
