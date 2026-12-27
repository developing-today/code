import bits.Word32

Consumer := {}.{}

signed_shift_source : Try(U32, Word32.Failure)
signed_shift_source = Word32.shift(Word32.Shift.LogicalRight, 0x8000_0000, 1)

expect match signed_shift_source {
    Ok(0x4000_0000) => Bool.True
    _ => Bool.False
}

expect Word32.signed_value(Word32.apply(Word32.Operation.Add, 0x7FFF_FFFF, 1)) == -2147483648
