import bits.Word32

Consumer := {}.{}

signed_shift_source : Try(U32, Word32.Failure)
signed_shift_source = Word32.shift(Word32.Shift.LogicalRight, 0x8000_0000, 1)

expect match signed_shift_source {
    Ok(0x4000_0000) => Bool.True
    _ => Bool.False
}

expect Word32.signed_value(Word32.apply(Word32.Operation.Add, 0x7FFF_FFFF, 1)) == -2147483648

expect match Word32.arithmetic_right(0xFFFF_FFFD, 1) {
    Ok(bits) => Word32.signed_value(bits) == -2
    Err(_) => Bool.False
}

expect match (Word32.arithmetic_right(0x8000_0000, 31),
    Word32.shift(Word32.Shift.LogicalRight, 0x8000_0000, 31)) {
    (Ok(0xFFFF_FFFF), Ok(1)) => Bool.True
    _ => Bool.False
}

expect match Word32.arithmetic_right(0x7FFF_FFFF, 31) {
    Ok(0) => Bool.True
    _ => Bool.False
}

expect match Word32.arithmetic_right(0x8000_0001, 0) {
    Ok(0x8000_0001) => Bool.True
    _ => Bool.False
}

expect match Word32.arithmetic_right(0x8000_0001, 32) {
    Err(Word32.Failure.ShiftOutOfRange(32)) => Bool.True
    _ => Bool.False
}

expect Word32.rotate(Word32.Shift.Left, 0x8123_4567, 32) == 0x8123_4567

expect List.all(List.map_with_index(List.repeat(0.U8, 64), |_, i| i), |amount|
    Word32.rotate(Word32.Shift.LogicalRight,
        Word32.rotate(Word32.Shift.Left, 0x8123_4567, amount), amount) == 0x8123_4567)
