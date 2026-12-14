import bits.Radix
import bits.WordExpr

WordExprConsumer := {}.{}

input : Try(WordExpr.Result, WordExpr.Failure)
input = WordExpr.evaluate(Radix.Base.Hexadecimal, "ff00_ff00 ^ ffff_0000")

expect match input {
    Err(_) => Bool.False
    Ok(answer) => answer.word == 0x00FF_FF00 and answer.rendered == "ffff00" and answer.signed == 16776960
}
