## Saturating unsigned 64-bit arithmetic: results stop at 0 and at the
## largest U64 instead of wrapping or crashing.
Sat := {}.{
    ## The largest U64.
    u64_max : U64
    u64_max = 18446744073709551615

    ## `a + b`, or `u64_max` when the sum would overflow.
    add : U64, U64 -> U64
    add = |a, b| if u64_max - a < b { u64_max } else { a + b }

    ## `a - b`, or 0 when `b` is larger.
    sub : U64, U64 -> U64
    sub = |a, b| if a < b { 0 } else { a - b }

    ## `a * b`, or `u64_max` when the product would overflow.
    mul : U64, U64 -> U64
    mul = |a, b| {
        if a == 0 or b == 0 {
            0
        } else if a > u64_max / b {
            u64_max
        } else {
            a * b
        }
    }

    ## The smaller of `a` and `b`.
    min : U64, U64 -> U64
    min = |a, b| if a < b { a } else { b }

    ## The larger of `a` and `b`.
    max : U64, U64 -> U64
    max = |a, b| if a > b { a } else { b }
}

expect Sat.add(18446744073709551610, 10) == 18446744073709551615
expect Sat.add(2, 3) == 5
expect Sat.sub(3, 5) == 0 and Sat.sub(5, 3) == 2
expect Sat.min(4, 9) == 4 and Sat.max(4, 9) == 9
expect Sat.u64_max == 18446744073709551615
expect Sat.mul(4294967296, 4294967296) == 18446744073709551615 and Sat.mul(0, 18446744073709551615) == 0 and Sat.mul(6, 7) == 42
