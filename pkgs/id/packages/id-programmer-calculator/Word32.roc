
## Explicit 32-bit arithmetic for the programmer-calculator witness.
## No word-size, wrap, or signed interpretation is inherited from a host.
Word32 := {}.{
    Operation := [And, Or, Xor, Add, Subtract].{}
    Shift := [Left, LogicalRight].{}
    Failure := [ShiftOutOfRange(U64), UnsignedOutOfRange, SignedOutOfRange].{}

    apply : Operation, U32, U32 -> U32
    apply = |operation, lhs, rhs| match operation {
        Operation.And => U32.bitwise_and(lhs, rhs)
        Operation.Or => U32.bitwise_or(lhs, rhs)
        Operation.Xor => U32.bitwise_xor(lhs, rhs)
        Operation.Add => U32.plus_wrap(lhs, rhs)
        Operation.Subtract => U32.minus_wrap(lhs, rhs)
    }

    ## Widen the factors, then retain exactly the low 32 product bits.
    multiply : U32, U32 -> U32
    multiply = |left, right| (left.to_u64() * right.to_u64()).to_u32_wrap()

    ## Reverse exactly four byte lanes, independent of host byte order.
    swap_bytes : U32 -> U32
    swap_bytes = |value| {
        high = U32.shl_wrap(U32.bitwise_and(value, 0x0000_00FF), 24)
        upper = U32.shl_wrap(U32.bitwise_and(value, 0x0000_FF00), 8)
        lower = U32.shr_zf_wrap(U32.bitwise_and(value, 0x00FF_0000), 8)
        low = U32.shr_zf_wrap(value, 24)
        U32.bitwise_or(U32.bitwise_or(high, upper), U32.bitwise_or(lower, low))
    }

    invert : U32 -> U32
    invert = |value| U32.bitwise_xor(value, 0xFFFF_FFFF)

    shift : Shift, U32, U64 -> Try(U32, Failure)
    shift = |direction, value, amount| {
        if amount >= 32 {
            Err(Failure.ShiftOutOfRange(amount))
        } else {
            bits = amount.to_u8_wrap()
            match direction {
                Shift.Left => Ok(U32.shl_wrap(value, bits))
                Shift.LogicalRight => Ok(U32.shr_zf_wrap(value, bits))
            }
        }
    }

    ## Rotate all 32 bits; unlike shift, the count wraps modulo 32.
    rotate : Shift, U32, U64 -> U32
    rotate = |direction, value, amount| {
        count = amount % 32
        if count == 0 {
            value
        } else {
            left = match direction {
                Shift.Left => count
                Shift.LogicalRight => 32 - count
            }
            U32.bitwise_or(U32.shl_wrap(value, left.to_u8_wrap()),
                U32.shr_zf_wrap(value, (32 - left).to_u8_wrap()))
        }
    }

    ## Right shift preserving the high sign bit. This does not change
    ## `shift(LogicalRight, ...)`, which always fills with zeros.
    arithmetic_right : U32, U64 -> Try(U32, Failure)
    arithmetic_right = |value, amount| {
        if amount >= 32 {
            Err(Failure.ShiftOutOfRange(amount))
        } else {
            bits = amount.to_u8_wrap()
            if value >= 0x8000_0000 {
                Ok(invert(U32.shr_zf_wrap(invert(value), bits)))
            } else {
                Ok(U32.shr_zf_wrap(value, bits))
            }
        }
    }

    ## Count set bits, including the high bit, treating the input as a word.
    count_ones : U32 -> U32
    count_ones = |value| count_set_bits(value, 0)

    ## Count zero bits in the 32-bit word (exact complement of `count_ones`).
    count_zeros : U32 -> U32
    count_zeros = |value| 32 - count_ones(value)

    ## Count leading zero bits from the most significant bit (32 for zero).
    leading_zeros : U32 -> U32
    leading_zeros = |value| if value == 0 { 32 } else { count_leading_zeros(value, 0) }

    ## Count trailing zero bits from the least significant bit (32 for zero).
    trailing_zeros : U32 -> U32
    trailing_zeros = |value| if value == 0 { 32 } else { count_trailing_zeros(value, 0) }

    ## Test whether bit `index` (0..31) is set.
    test_bit : U32, U64 -> Try(Bool, Failure)
    test_bit = |value, index| {
        if index >= 32 {
            Err(Failure.ShiftOutOfRange(index))
        } else {
            Ok(U32.bitwise_and(U32.shr_zf_wrap(value, index.to_u8_wrap()), 1) == 1)
        }
    }

    ## Set (`Bool.True`) or clear (`Bool.False`) bit `index` (0..31).
    set_bit : U32, U64, Bool -> Try(U32, Failure)
    set_bit = |value, index, enabled| {
        if index >= 32 {
            Err(Failure.ShiftOutOfRange(index))
        } else {
            mask = U32.shl_wrap(1, index.to_u8_wrap())
            if enabled {
                Ok(U32.bitwise_or(value, mask))
            } else {
                Ok(U32.bitwise_and(value, invert(mask)))
            }
        }
    }

    ## Flip bit `index` (0..31).
    toggle_bit : U32, U64 -> Try(U32, Failure)
    toggle_bit = |value, index| {
        if index >= 32 {
            Err(Failure.ShiftOutOfRange(index))
        } else {
            mask = U32.shl_wrap(1, index.to_u8_wrap())
            Ok(U32.bitwise_xor(value, mask))
        }
    }

    ## True when `value` has exactly one bit set.
    is_power_of_two : U32 -> Bool
    is_power_of_two = |value| value != 0 and U32.bitwise_and(value, U32.minus_wrap(value, 1)) == 0

    ## Extract little-endian byte lane `lane` (0 = least significant .. 3 = most significant).
    get_byte : U32, U64 -> Try(U8, Failure)
    get_byte = |value, lane| {
        if lane >= 4 {
            Err(Failure.ShiftOutOfRange(lane))
        } else {
            shift_bits = (lane * 8).to_u8_wrap()
            Ok(U32.bitwise_and(U32.shr_zf_wrap(value, shift_bits), 0xFF).to_u8_wrap())
        }
    }

    ## Low 16-bit half of the 32-bit word (`value & 0x0000_FFFF`).
    low_half : U32 -> U32
    low_half = |value| U32.bitwise_and(value, 0x0000_FFFF)

    ## High 16-bit half of the 32-bit word (`value >> 16`).
    high_half : U32 -> U32
    high_half = |value| U32.shr_zf_wrap(value, 16)

    from_unsigned : U64 -> Try(U32, Failure)
    from_unsigned = |value| {
        if value > 4294967295 {
            Err(Failure.UnsignedOutOfRange)
        } else {
            Ok(value.to_u32_wrap())
        }
    }

    ## Interpret the same bits as signed two's complement in an I64.
    signed_value : U32 -> I64
    signed_value = |bits| {
        widened = bits.to_i64()
        if widened >= 2147483648 { widened - 4294967296 } else { widened }
    }

    from_signed : I64 -> Try(U32, Failure)
    from_signed = |value| {
        if value < -2147483648 or value > 2147483647 {
            Err(Failure.SignedOutOfRange)
        } else if value < 0 {
            Ok((value + 4294967296).to_u32_wrap())
        } else {
            Ok(value.to_u32_wrap())
        }
    }
}

count_set_bits : U32, U32 -> U32
count_set_bits = |value, total| {
    if value == 0 {
        total
    } else {
        count_set_bits(U32.bitwise_and(value, U32.minus_wrap(value, 1)), total + 1)
    }
}

count_leading_zeros : U32, U32 -> U32
count_leading_zeros = |value, total| {
    if value >= 0x8000_0000 {
        total
    } else {
        count_leading_zeros(U32.shl_wrap(value, 1), total + 1)
    }
}

count_trailing_zeros : U32, U32 -> U32
count_trailing_zeros = |value, total| {
    if U32.bitwise_and(value, 1) == 1 {
        total
    } else {
        count_trailing_zeros(U32.shr_zf_wrap(value, 1), total + 1)
    }
}

expect Word32.apply(Word32.Operation.And, 0xF0F0_0F0F, 0xFF00_FF00) == 0xF000_0F00
expect Word32.apply(Word32.Operation.Or, 0x8000_0000, 0x0000_0001) == 0x8000_0001
expect Word32.apply(Word32.Operation.Xor, 0xAAAA_AAAA, 0x5555_5555) == 0xFFFF_FFFF
expect Word32.invert(0) == 0xFFFF_FFFF and Word32.invert(0xFFFF_FFFF) == 0
expect Word32.apply(Word32.Operation.Add, 0xFFFF_FFFF, 1) == 0
expect Word32.apply(Word32.Operation.Add, 0x7FFF_FFFF, 1) == 0x8000_0000
expect Word32.apply(Word32.Operation.Subtract, 0, 1) == 0xFFFF_FFFF

expect match Word32.shift(Word32.Shift.Left, 0xA101_0001, 0) {
    Ok(0xA101_0001) => Bool.True
    _ => Bool.False
}
expect match Word32.shift(Word32.Shift.Left, 1, 31) {
    Ok(0x8000_0000) => Bool.True
    _ => Bool.False
}
expect match Word32.shift(Word32.Shift.Left, 0x8000_0000, 1) {
    Ok(0) => Bool.True
    _ => Bool.False
}
expect match Word32.shift(Word32.Shift.LogicalRight, 0xFFFF_FFFF, 31) {
    Ok(1) => Bool.True
    _ => Bool.False
}
expect match Word32.shift(Word32.Shift.LogicalRight, 0x8000_0000, 32) {
    Err(Word32.Failure.ShiftOutOfRange(32)) => Bool.True
    _ => Bool.False
}
expect match Word32.shift(Word32.Shift.Left, 1, 256) {
    Err(Word32.Failure.ShiftOutOfRange(256)) => Bool.True
    _ => Bool.False
}

expect Word32.signed_value(0x8000_0000) == -2147483648 and Word32.signed_value(0xFFFF_FFFF) == -1
expect Word32.signed_value(0x7FFF_FFFF) == 2147483647 and Word32.signed_value(0) == 0
expect match Word32.from_signed(-2147483648) {
    Ok(0x8000_0000) => Bool.True
    _ => Bool.False
}
expect match Word32.from_signed(2147483648) {
    Err(Word32.Failure.SignedOutOfRange) => Bool.True
    _ => Bool.False
}
expect match Word32.from_unsigned(4294967295) {
    Ok(0xFFFF_FFFF) => Bool.True
    _ => Bool.False
}
expect match Word32.from_unsigned(4294967296) {
    Err(Word32.Failure.UnsignedOutOfRange) => Bool.True
    _ => Bool.False
}

expect Word32.count_zeros(0) == 32 and Word32.count_zeros(0xFFFF_FFFF) == 0
expect Word32.count_ones(0xA5A5_5A5A) + Word32.count_zeros(0xA5A5_5A5A) == 32
expect Word32.leading_zeros(0) == 32 and Word32.leading_zeros(0x8000_0000) == 0
expect Word32.leading_zeros(1) == 31 and Word32.leading_zeros(0x00F0_0000) == 8
expect Word32.trailing_zeros(0) == 32 and Word32.trailing_zeros(1) == 0
expect Word32.trailing_zeros(0x8000_0000) == 31 and Word32.trailing_zeros(0x0010_0000) == 20
expect match Word32.test_bit(0x8000_0001, 31) {
    Ok(Bool.True) => Bool.True
    _ => Bool.False
}
expect match Word32.test_bit(0x8000_0001, 1) {
    Ok(Bool.False) => Bool.True
    _ => Bool.False
}
expect match Word32.test_bit(0, 32) {
    Err(Word32.Failure.ShiftOutOfRange(32)) => Bool.True
    _ => Bool.False
}
expect match Word32.set_bit(0, 31, Bool.True) {
    Ok(0x8000_0000) => Bool.True
    _ => Bool.False
}
expect match Word32.set_bit(0xFFFF_FFFF, 0, Bool.False) {
    Ok(0xFFFF_FFFE) => Bool.True
    _ => Bool.False
}
expect match Word32.set_bit(0, 32, Bool.True) {
    Err(Word32.Failure.ShiftOutOfRange(32)) => Bool.True
    _ => Bool.False
}
expect match Word32.toggle_bit(0x0000_0001, 0) {
    Ok(0) => Bool.True
    _ => Bool.False
}
expect match Word32.toggle_bit(0, 31) {
    Ok(0x8000_0000) => Bool.True
    _ => Bool.False
}
expect match Word32.toggle_bit(0, 32) {
    Err(Word32.Failure.ShiftOutOfRange(32)) => Bool.True
    _ => Bool.False
}
expect !Word32.is_power_of_two(0) and Word32.is_power_of_two(1) and
    Word32.is_power_of_two(0x8000_0000) and !Word32.is_power_of_two(3)
expect match Word32.get_byte(0x1234_5678, 0) {
    Ok(0x78) => Bool.True
    _ => Bool.False
}
expect match Word32.get_byte(0x1234_5678, 3) {
    Ok(0x12) => Bool.True
    _ => Bool.False
}
expect match Word32.get_byte(0x1234_5678, 4) {
    Err(Word32.Failure.ShiftOutOfRange(4)) => Bool.True
    _ => Bool.False
}
expect Word32.low_half(0x1234_5678) == 0x5678 and Word32.high_half(0x1234_5678) == 0x1234
