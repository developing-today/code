import bits.Radix
import bits.WordExpr
import bits.Word32

WordExprConsumer := {}.{}

input : Try(WordExpr.Result, WordExpr.Failure)
input = WordExpr.evaluate(Radix.Base.Hexadecimal, "ff00_ff00 ^ ffff_0000")

expect match input {
    Err(_) => Bool.False
    Ok(answer) => answer.word == 0x00FF_FF00 and answer.rendered == "ffff00" and answer.signed == 16776960
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "80000001 rol 33") {
    Ok(answer) => answer.word == 3 and answer.rendered == "3" and answer.signed == 3
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "1 ror 1") {
    Ok(answer) => answer.word == 0x8000_0000 and answer.signed == -2147483648
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "80000001 ror 0x1") {
    Err(WordExpr.Failure.BadShiftCount(Radix.Failure.WrongPrefix)) => Bool.True
    _ => Bool.False
}

expect match (WordExpr.evaluate(Radix.Base.Hexadecimal, "80000001 sar 1"),
              WordExpr.evaluate(Radix.Base.Hexadecimal, "80000001 >> 1")) {
    (Ok(signed), Ok(logical)) => signed.word == 0xC000_0000 and signed.signed == -1073741824 and logical.word == 0x4000_0000
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "80000000 sar 32") {
    Err(WordExpr.Failure.ShiftRejected(Word32.Failure.ShiftOutOfRange(32))) => Bool.True
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "popcnt ffffffff") {
    Ok(answer) => answer.word == 32 and answer.rendered == "20" and answer.signed == 32
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Binary, "popcnt 0b10101") {
    Ok(answer) => answer.word == 3 and answer.rendered == "11"
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "popcnt 80000000") {
    Ok(answer) => answer.word == 1
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Decimal, "popcnt 0") {
    Ok(answer) => answer.word == 0
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "ffffffff * ffffffff") {
    Ok(answer) => answer.word == 1 and answer.rendered == "1" and answer.signed == 1
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "7fffffff * 2") {
    Ok(answer) => answer.word == 0xFFFF_FFFE and answer.rendered == "fffffffe" and answer.signed == -2
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Decimal, "2 * bad") {
    Err(WordExpr.Failure.BadWord(problem)) => problem.operand == 2
    _ => Bool.False
}

expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "bswap 0x0102_0304") {
    Ok(result) => result.word == 0x0403_0201 and result.rendered == "4030201"
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "bswap 80") {
    Ok(result) => result.word == 0x8000_0000 and result.signed == -2147483648
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Decimal, "bswap 1") {
    Ok(result) => result.word == 16777216 and result.rendered == "16777216"
    _ => Bool.False
}
expect match WordExpr.evaluate(Radix.Base.Hexadecimal, "bswap") {
    Err(WordExpr.Failure.InvalidShape) => Bool.True
    _ => Bool.False
}
expect Word32.swap_bytes(Word32.swap_bytes(0xCAFE_BABE)) == 0xCAFE_BABE
