import Radix
import Word32

## A bounded single-operation calculator expression. Binary operators and
## unary "~", "popcnt" and "bswap" must be their own ASCII-space-delimited tokens. Words use the
## chosen radix; shift and rotate counts are always decimal.
WordExpr := {}.{
    Result := { word : U32, rendered : Str, signed : I64 }.{}
    Failure := [
        TooLong, InvalidShape, UnsupportedOperator,
        BadWord({ operand : U64, reason : Radix.Failure }),
        BadShiftCount(Radix.Failure),
        ShiftRejected(Word32.Failure),
    ].{}

    evaluate : Radix.Base, Str -> Try(Result, Failure)
    evaluate = |base, text| {
        if Str.count_utf8_bytes(text) > 256 {
            Err(Failure.TooLong)
        } else {
            words = List.keep_if(Str.split_on(text, " "), |piece| piece != "")
            match List.len(words) {
                1 => {
                    raw = List.get(words, 0) ?? ""
                    if is_unary_operator(raw) { Err(Failure.InvalidShape) }
                    else { show(base, read_word(base, raw, 1)) }
                }
                2 => {
                    operand = List.get(words, 1) ?? ""
                    match List.get(words, 0) ?? "" {
                        "~" => unary(base, operand, Word32.invert)
                        "popcnt" => unary(base, operand, Word32.count_ones)
                        "bswap" => unary(base, operand, Word32.swap_bytes)
                        _ => Err(Failure.InvalidShape)
                    }
                }
                3 => show(base, binary(base, List.get(words, 0) ?? "", List.get(words, 1) ?? "", List.get(words, 2) ?? ""))
                _ => Err(Failure.InvalidShape)
            }
        }
    }

    ## Return Bool.True iff token is a supported unary prefix operator.
    is_unary_operator : Str -> Bool
    is_unary_operator = |op| op == "~" or op == "popcnt" or op == "bswap"

    ## Return Bool.True iff token is a supported binary infix operator.
    is_binary_operator : Str -> Bool
    is_binary_operator = |op| match op {
        "+" | "-" | "*" | "&" | "|" | "^" | "<<" | ">>" | "rol" | "ror" | "sar" => Bool.True
        _ => Bool.False
    }
}

read_word : Radix.Base, Str, U64 -> Try(U32, WordExpr.Failure)
read_word = |base, text, operand| match Radix.parse(base, text) {
    Err(reason) => Err(WordExpr.Failure.BadWord({ operand, reason }))
    Ok(word) => Ok(word)
}

unary : Radix.Base, Str, (U32 -> U32) -> Try(WordExpr.Result, WordExpr.Failure)
unary = |base, operand, op| match read_word(base, operand, 1) {
    Err(reason) => Err(reason)
    Ok(word) => show(base, Ok(op(word)))
}

show : Radix.Base, Try(U32, WordExpr.Failure) -> Try(WordExpr.Result, WordExpr.Failure)
show = |base, answer| match answer {
    Err(reason) => Err(reason)
    Ok(word) => Ok({ word, rendered: Radix.format(base, word), signed: Word32.signed_value(word) })
}

binary : Radix.Base, Str, Str, Str -> Try(U32, WordExpr.Failure)
binary = |base, lhs, op, rhs| match op {
    "+" => apply_operator(base, lhs, rhs, Word32.Operation.Add)
    "-" => apply_operator(base, lhs, rhs, Word32.Operation.Subtract)
    "*" => apply_transform(base, lhs, rhs, Word32.multiply)
    "&" => apply_operator(base, lhs, rhs, Word32.Operation.And)
    "|" => apply_operator(base, lhs, rhs, Word32.Operation.Or)
    "^" => apply_operator(base, lhs, rhs, Word32.Operation.Xor)
    "<<" => apply_shift(base, lhs, rhs, ShiftWord(Word32.Shift.Left))
    ">>" => apply_shift(base, lhs, rhs, ShiftWord(Word32.Shift.LogicalRight))
    "rol" => apply_shift(base, lhs, rhs, RotateWord(Word32.Shift.Left))
    "ror" => apply_shift(base, lhs, rhs, RotateWord(Word32.Shift.LogicalRight))
    "sar" => apply_shift(base, lhs, rhs, SignedRight)
    _ => Err(WordExpr.Failure.UnsupportedOperator)
}

apply_operator : Radix.Base, Str, Str, Word32.Operation -> Try(U32, WordExpr.Failure)
apply_operator = |base, lhs, rhs, op| apply_transform(base, lhs, rhs, |left, right| Word32.apply(op, left, right))

apply_transform : Radix.Base, Str, Str, (U32, U32 -> U32) -> Try(U32, WordExpr.Failure)
apply_transform = |base, lhs, rhs, transform| match read_word(base, lhs, 1) {
    Err(reason) => Err(reason)
    Ok(left) => match read_word(base, rhs, 2) {
        Err(reason) => Err(reason)
        Ok(right) => Ok(transform(left, right))
    }
}

BitMotion : [ShiftWord(Word32.Shift), RotateWord(Word32.Shift), SignedRight]

apply_shift : Radix.Base, Str, Str, BitMotion -> Try(U32, WordExpr.Failure)
apply_shift = |base, lhs, raw_count, motion| match read_word(base, lhs, 1) {
    Err(reason) => Err(reason)
    Ok(word) => match Radix.parse(Radix.Base.Decimal, raw_count) {
        Err(reason) => Err(WordExpr.Failure.BadShiftCount(reason))
        Ok(count) => {
            amount = count.to_u64()
            result = match motion {
                ShiftWord(direction) => Word32.shift(direction, word, amount)
                RotateWord(direction) => Ok(Word32.rotate(direction, word, amount))
                SignedRight => Word32.arithmetic_right(word, amount)
            }
            match result {
                Err(reason) => Err(WordExpr.Failure.ShiftRejected(reason))
                Ok(output) => Ok(output)
            }
        }
    }
}

answer_is : Radix.Base, Str, U32, Str, I64 -> Bool
answer_is = |base, text, expected_word, expected_render, expected_signed| match WordExpr.evaluate(base, text) {
    Err(_) => Bool.False
    Ok(answer) => answer.word == expected_word and answer.rendered == expected_render and answer.signed == expected_signed
}

expect answer_is(Radix.Base.Hexadecimal, " 0XFFFF_ffff  +  1 ", 0, "0", 0)
expect answer_is(Radix.Base.Decimal, "0 - 1", 4294967295, "4294967295", 0 - 1)
expect answer_is(Radix.Base.Hexadecimal, "0xf0 & 0xac", 160, "a0", 160)
expect answer_is(Radix.Base.Hexadecimal, "1 | f0", 241, "f1", 241)
expect answer_is(Radix.Base.Binary, "0b1010 ^ 1111", 5, "101", 5)
expect answer_is(Radix.Base.Hexadecimal, "~ 0", 4294967295, "ffffffff", 0 - 1)
expect answer_is(Radix.Base.Hexadecimal, "80000000 >> 1", 1073741824, "40000000", 1073741824)
expect answer_is(Radix.Base.Hexadecimal, "1 << 10", 1024, "400", 1024)
expect answer_is(Radix.Base.Hexadecimal, "1 << 31", 2147483648, "80000000", 0 - 2147483648)
expect answer_is(Radix.Base.Octal, "0o123", 83, "123", 83)

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "1 + 2 + 3") {
    Err(WordExpr.Failure.InvalidShape) => Bool.True
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "  ~  ") {
    Err(WordExpr.Failure.InvalidShape) => Bool.True
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "10 / 2") {
    Err(WordExpr.Failure.UnsupportedOperator) => Bool.True
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Binary, "10 + 2") {
    Err(WordExpr.Failure.BadWord(problem)) => match problem.reason {
        Radix.Failure.InvalidDigit(byte) => byte == 1 and problem.operand == 2
        _ => Bool.False
    }
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Decimal, "4294967296 + 1") {
    Err(WordExpr.Failure.BadWord(problem)) => match problem.reason {
        Radix.Failure.Overflow => problem.operand == 1
        _ => Bool.False
    }
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "1 >> 0x1") {
    Err(WordExpr.Failure.BadShiftCount(Radix.Failure.WrongPrefix)) => Bool.True
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "1 << 32") {
    Err(WordExpr.Failure.ShiftRejected(Word32.Failure.ShiftOutOfRange(amount))) => amount == 32
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Decimal, Str.join_with(List.repeat(" ", 257), "")) {
    Err(WordExpr.Failure.TooLong) => Bool.True
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Binary, "1 << 31") {
    Err(_) => Bool.False
    Ok(before) => match WordExpr.evaluate(Radix.Base.Binary, before.rendered) {
        Err(_) => Bool.False
        Ok(after) => before.word == after.word and before.signed == after.signed and before.rendered == after.rendered
    }
}

expect answer_is(Radix.Base.Hexadecimal, "popcnt 0xF0F0_000F", 12, "c", 12)
expect answer_is(Radix.Base.Hexadecimal, "bswap 0x12345678", 0x78563412, "78563412", 0x78563412)
expect answer_is(Radix.Base.Decimal, "6 * 7", 42, "42", 42)
expect answer_is(Radix.Base.Hexadecimal, "0x80000001 rol 1", 3, "3", 3)
expect answer_is(Radix.Base.Hexadecimal, "0x00000003 ror 1", 0x80000001, "80000001", 0 - 2147483647)
expect answer_is(Radix.Base.Hexadecimal, "0x80000000 sar 1", 0xC0000000, "c0000000", 0 - 1073741824)

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "popcnt") {
    Err(WordExpr.Failure.InvalidShape) => Bool.True
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "bswap") {
    Err(WordExpr.Failure.InvalidShape) => Bool.True
    _ => Bool.False
}

expect WordExpr.is_unary_operator("~")
expect WordExpr.is_unary_operator("popcnt")
expect WordExpr.is_unary_operator("bswap")
expect !WordExpr.is_unary_operator("+")
expect WordExpr.is_binary_operator("+")
expect WordExpr.is_binary_operator("rol")
expect WordExpr.is_binary_operator("sar")
expect !WordExpr.is_binary_operator("/")
expect !WordExpr.is_binary_operator("popcnt")
