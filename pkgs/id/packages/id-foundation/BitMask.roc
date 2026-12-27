## Pure deterministic 64-bit capability and feature flag mask portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Uses exact `U64` integer arithmetic with bounds-checked bit indices (`0..63`) and zero host-specific bitwise dependencies.
BitMask := {}.{
    ## Empty bitmask with all 64 flags cleared.
    empty : U64
    empty = 0

    pow2_acc : U64, U64 -> U64
    pow2_acc = |remaining, acc| {
        if remaining == 0 {
            acc
        } else {
            pow2_acc(remaining - 1, acc * 2)
        }
    }

    ## Exact integer weight `2^bit` for `bit` in `0..63`.
    bit_weight : U64 -> Try(U64, [BitOutOfRange])
    bit_weight = |bit| {
        if bit >= 64 {
            Err(BitOutOfRange)
        } else {
            Ok(pow2_acc(bit, 1))
        }
    }

    ## Create a bitmask with only `bit` (`0..63`) set.
    single : U64 -> Try(U64, [BitOutOfRange])
    single = |bit| bit_weight(bit)

    ## True when no flags are set.
    is_empty : U64 -> Bool
    is_empty = |mask| mask == 0

    ## True when `bit` (`0..63`) is set in `mask`.
    has_bit : U64, U64 -> Try(Bool, [BitOutOfRange])
    has_bit = |mask, bit| {
        match bit_weight(bit) {
            Ok(weight) => Ok((mask // weight) % 2 == 1)
            Err(err) => Err(err)
        }
    }

    ## Return `mask` with `bit` (`0..63`) set.
    set : U64, U64 -> Try(U64, [BitOutOfRange])
    set = |mask, bit| {
        match bit_weight(bit) {
            Ok(weight) => {
                if (mask // weight) % 2 == 1 {
                    Ok(mask)
                } else {
                    Ok(mask + weight)
                }
            }
            Err(err) => Err(err)
        }
    }

    ## Return `mask` with `bit` (`0..63`) cleared.
    clear : U64, U64 -> Try(U64, [BitOutOfRange])
    clear = |mask, bit| {
        match bit_weight(bit) {
            Ok(weight) => {
                if (mask // weight) % 2 == 1 {
                    Ok(mask - weight)
                } else {
                    Ok(mask)
                }
            }
            Err(err) => Err(err)
        }
    }

    ## Flip `bit` (`0..63`) in `mask`.
    toggle : U64, U64 -> Try(U64, [BitOutOfRange])
    toggle = |mask, bit| {
        match bit_weight(bit) {
            Ok(weight) => {
                if (mask // weight) % 2 == 1 {
                    Ok(mask - weight)
                } else {
                    Ok(mask + weight)
                }
            }
            Err(err) => Err(err)
        }
    }

    ## Bitwise union (`a | b`) combining all flags present in either mask.
    union : U64, U64 -> U64
    union = |a, b| {
        if a == 0 {
            b
        } else if b == 0 {
            a
        } else {
            low = if (a % 2 == 1) or (b % 2 == 1) { 1 } else { 0 }
            (union(a // 2, b // 2) * 2) + low
        }
    }

    ## Bitwise intersection (`a & b`) keeping only flags present in both masks.
    intersect : U64, U64 -> U64
    intersect = |a, b| {
        if a == 0 or b == 0 {
            0
        } else {
            low = if (a % 2 == 1) and (b % 2 == 1) { 1 } else { 0 }
            (intersect(a // 2, b // 2) * 2) + low
        }
    }

    ## Bitwise set difference (`a & ~b`) removing all flags in `b` from `a`.
    difference : U64, U64 -> U64
    difference = |a, b| {
        if a == 0 {
            0
        } else if b == 0 {
            a
        } else {
            low = if (a % 2 == 1) and (b % 2 == 0) { 1 } else { 0 }
            (difference(a // 2, b // 2) * 2) + low
        }
    }

    ## True when every flag in `required` is set in `mask`.
    has_all : U64, U64 -> Bool
    has_all = |mask, required| intersect(mask, required) == required

    ## True when at least one flag in `wanted` is set in `mask`.
    has_any : U64, U64 -> Bool
    has_any = |mask, wanted| intersect(mask, wanted) != 0

    count_acc : U64, U64 -> U64
    count_acc = |remaining, acc| {
        if remaining == 0 {
            acc
        } else {
            count_acc(remaining // 2, acc + (remaining % 2))
        }
    }

    ## Number of set flags (population count) in `mask`.
    count_ones : U64 -> U64
    count_ones = |mask| count_acc(mask, 0)
}

expect BitMask.is_empty(BitMask.empty) == Bool.True
expect BitMask.single(0) == Ok(1)
expect BitMask.single(3) == Ok(8)
expect BitMask.single(63) == Ok(9223372036854775808)
expect BitMask.single(64) == Err(BitOutOfRange)
expect BitMask.has_bit(0, 64) == Err(BitOutOfRange)
expect BitMask.set(0, 64) == Err(BitOutOfRange)
expect BitMask.clear(0, 64) == Err(BitOutOfRange)
expect BitMask.toggle(0, 64) == Err(BitOutOfRange)
expect {
    match BitMask.set(BitMask.empty, 1) {
        Ok(m1) => {
            match BitMask.set(m1, 3) {
                Ok(m2) => {
                    BitMask.has_bit(m2, 1) == Ok(Bool.True)
                        and BitMask.has_bit(m2, 2) == Ok(Bool.False)
                        and BitMask.has_bit(m2, 3) == Ok(Bool.True)
                        and BitMask.set(m2, 3) == Ok(m2)
                        and BitMask.clear(m2, 1) == Ok(8)
                        and BitMask.clear(m2, 2) == Ok(m2)
                        and BitMask.toggle(m2, 2) == Ok(14)
                        and BitMask.toggle(m2, 3) == Ok(2)
                        and BitMask.count_ones(m2) == 2
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
expect {
    a = 10 # bits 1, 3
    b = 12 # bits 2, 3
    BitMask.union(a, b) == 14
        and BitMask.intersect(a, b) == 8
        and BitMask.difference(a, b) == 2
        and BitMask.has_all(14, a) == Bool.True
        and BitMask.has_all(10, b) == Bool.False
        and BitMask.has_any(10, b) == Bool.True
        and BitMask.has_any(2, 4) == Bool.False
        and BitMask.count_ones(14) == 3
}
