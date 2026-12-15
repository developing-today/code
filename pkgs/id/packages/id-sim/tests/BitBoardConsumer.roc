import sim.BitBoard

BitBoardConsumer := {}.{}

# Oracle: for every selected cell, the U64 mask has that cell and no other.
contains_exactly : BitBoard.Bits, U64, U64 -> Bool
contains_exactly = |bits, selected, probe| {
    if probe == BitBoard.width {
        Bool.True
    } else {
        BitBoard.contains(bits, probe) == (probe == selected) and
            contains_exactly(bits, selected, probe + 1)
    }
}

# Property: set/clear/toggle preserve the one-hot model at all 64 positions.
one_hot_transitions : U64 -> Bool
one_hot_transitions = |position| {
    if position == BitBoard.width {
        Bool.True
    } else {
        match BitBoard.set(BitBoard.empty, position) {
            Err(_) => Bool.False
            Ok(bits) => {
                exact = contains_exactly(bits, position, 0)
                set_idempotent = BitBoard.set(bits, position) == Ok(bits)
                clear_empty = BitBoard.clear(bits, position) == Ok(BitBoard.empty)
                toggle_empty = BitBoard.toggle(bits, position) == Ok(BitBoard.empty)
                toggling_twice = match BitBoard.toggle(bits, position) {
                    Err(_) => Bool.False
                    Ok(flipped) => BitBoard.toggle(flipped, position) == Ok(BitBoard.empty)
                }
                exact and set_idempotent and clear_empty and toggle_empty and toggling_twice and
                    one_hot_transitions(position + 1)
            }
        }
    }
}

expect one_hot_transitions(0)

# Oracle: an out-of-range position is rejected instead of shifting modulo 64.
expect !BitBoard.contains(1, BitBoard.width) and
    BitBoard.set(BitBoard.empty, BitBoard.width) == Err(Outside) and
    BitBoard.clear(BitBoard.empty, BitBoard.width) == Err(Outside) and
    BitBoard.toggle(BitBoard.empty, BitBoard.width) == Err(Outside)
