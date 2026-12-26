## Pure deterministic memory, chunk, and buffer alignment arithmetic portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Guards against zero-alignment division and unsigned underflow so binary codecs and block stores share identical boundary math.
Align := {}.{
    ## True when `value` is an exact multiple of `alignment` (`alignment > 0`).
    is_aligned : U64, U64 -> Try(Bool, [InvalidAlignment])
    is_aligned = |value, alignment| {
        if alignment == 0 {
            Err(InvalidAlignment)
        } else {
            Ok((value % alignment) == 0)
        }
    }

    ## Byte offset of `value` within its `alignment`-sized block (`0..alignment-1`).
    offset_in_block : U64, U64 -> Try(U64, [InvalidAlignment])
    offset_in_block = |value, alignment| {
        if alignment == 0 {
            Err(InvalidAlignment)
        } else {
            Ok(value % alignment)
        }
    }

    ## Bytes of padding required to reach the next `alignment` boundary (`0` if already aligned).
    padding_for : U64, U64 -> Try(U64, [InvalidAlignment])
    padding_for = |value, alignment| {
        if alignment == 0 {
            Err(InvalidAlignment)
        } else {
            rem = value % alignment
            if rem == 0 { Ok(0) } else { Ok(alignment - rem) }
        }
    }

    ## Round `value` down to the largest multiple of `alignment` not exceeding `value`.
    align_down : U64, U64 -> Try(U64, [InvalidAlignment])
    align_down = |value, alignment| {
        if alignment == 0 {
            Err(InvalidAlignment)
        } else {
            Ok(value - (value % alignment))
        }
    }

    ## Round `value` up to the smallest multiple of `alignment` at or above `value`.
    align_up : U64, U64 -> Try(U64, [InvalidAlignment])
    align_up = |value, alignment| {
        if alignment == 0 {
            Err(InvalidAlignment)
        } else {
            rem = value % alignment
            if rem == 0 { Ok(value) } else { Ok(value + (alignment - rem)) }
        }
    }

    ## Minimum number of `alignment`-sized blocks needed to hold `value` bytes (`0` when `value == 0`).
    block_count : U64, U64 -> Try(U64, [InvalidAlignment])
    block_count = |value, alignment| {
        if alignment == 0 {
            Err(InvalidAlignment)
        } else if value == 0 {
            Ok(0)
        } else {
            Ok(((value - 1) // alignment) + 1)
        }
    }
}

expect Align.is_aligned(0, 0) == Err(InvalidAlignment)
expect Align.offset_in_block(13, 0) == Err(InvalidAlignment)
expect Align.padding_for(13, 0) == Err(InvalidAlignment)
expect Align.align_down(13, 0) == Err(InvalidAlignment)
expect Align.align_up(13, 0) == Err(InvalidAlignment)
expect Align.block_count(13, 0) == Err(InvalidAlignment)
expect Align.is_aligned(0, 8) == Ok(Bool.True)
expect Align.is_aligned(16, 8) == Ok(Bool.True)
expect Align.is_aligned(13, 8) == Ok(Bool.False)
expect Align.offset_in_block(13, 8) == Ok(5)
expect Align.padding_for(13, 8) == Ok(3)
expect Align.padding_for(16, 8) == Ok(0)
expect Align.align_down(13, 8) == Ok(8)
expect Align.align_down(16, 8) == Ok(16)
expect Align.align_up(13, 8) == Ok(16)
expect Align.align_up(16, 8) == Ok(16)
expect Align.block_count(0, 8) == Ok(0)
expect Align.block_count(1, 8) == Ok(1)
expect Align.block_count(8, 8) == Ok(1)
expect Align.block_count(9, 8) == Ok(2)
