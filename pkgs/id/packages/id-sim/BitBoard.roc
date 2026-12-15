## Store a board of up to 64 cells in one U64 mask.
BitBoard := {}.{
    Bits := U64

    width : U64
    width = 64

    ## Return a board with no occupied cells.
    empty : Bits
    empty = 0

    ## Positions outside 0..63 are absent, never wrapped by the shift.
    contains : Bits, U64 -> Bool
    contains = |bits, position| {
        if position >= width {
            Bool.False
        } else {
            U64.bitwise_and(bits, U64.shl_wrap(1, position)) != 0
        }
    }

    ## Mark one cell, preserving every other bit.
    set : Bits, U64 -> Try(Bits, [Outside])
    set = |bits, position| {
        if position >= width {
            Err(Outside)
        } else {
            Ok(U64.bitwise_or(bits, U64.shl_wrap(1, position)))
        }
    }

    ## Clear one cell, preserving every other bit.
    clear : Bits, U64 -> Try(Bits, [Outside])
    clear = |bits, position| {
        if position >= width {
            Err(Outside)
        } else {
            mask = U64.bitwise_xor(U64.shl_wrap(1, position), 18446744073709551615)
            Ok(U64.bitwise_and(bits, mask))
        }
    }

    ## Flip one cell, preserving every other bit.
    toggle : Bits, U64 -> Try(Bits, [Outside])
    toggle = |bits, position| {
        if position >= width {
            Err(Outside)
        } else {
            Ok(U64.bitwise_xor(bits, U64.shl_wrap(1, position)))
        }
    }
}
