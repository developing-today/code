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

expect Word32.count_zeros(0x00FF_00FF) == 16 and
    Word32.leading_zeros(0x0001_0000) == 15 and
    Word32.trailing_zeros(0x0001_0000) == 16

expect match Word32.set_bit(0x0000_0001, 31, Bool.True) {
    Ok(word) => match Word32.test_bit(word, 31) {
        Ok(Bool.True) => word == 0x8000_0001
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match Word32.set_bit(0x8000_0001, 31, Bool.False) {
    Ok(1) => Bool.True
    _ => Bool.False
}

expect match Word32.test_bit(0xFFFF_FFFF, 64) {
    Err(Word32.Failure.ShiftOutOfRange(64)) => Bool.True
    _ => Bool.False
}
