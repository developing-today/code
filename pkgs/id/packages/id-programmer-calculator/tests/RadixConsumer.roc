import bits.Radix
import bits.Word32

RadixConsumer := {}.{}

operand : Try(U32, Radix.Failure)
operand = Radix.parse(Radix.Base.Hexadecimal, "0xff_ff")

expect match operand {
    Err(_) => Bool.False
    Ok(word) => {
        next = Word32.apply(Word32.Operation.Add, word, 1)
        Radix.format(Radix.Base.Hexadecimal, next) == "10000" and
        Radix.format(Radix.Base.Decimal, next) == "65536"
    }
}
