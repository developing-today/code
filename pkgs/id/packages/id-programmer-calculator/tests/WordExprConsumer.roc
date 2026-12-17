import bits.Radix
import bits.WordExpr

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
