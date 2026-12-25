import live.Sequence

SequenceDeltaConsumer := {}.{}

expect match (
    Sequence.delta(10, 10),
    Sequence.delta(65534, 2),
    Sequence.delta(2, 65534),
    Sequence.delta(0, 32767),
    Sequence.delta(0, 32769),
) {
    (Ok(0), Ok(4), Ok(-4), Ok(32767), Ok(-32767)) => Bool.True
    _ => Bool.False
}

expect match (
    Sequence.delta(0, 32768),
    Sequence.delta(32768, 0),
    Sequence.delta(65536, 0),
    Sequence.delta(0, 65536),
) {
    (Err(Ambiguous), Err(Ambiguous), Err(OutOfRange), Err(OutOfRange)) => Bool.True
    _ => Bool.False
}

expect match (
    Sequence.advance_by(65534, 5),
    Sequence.advance_by(42, 65536),
    Sequence.advance_by(10, 18446744073709551615),
    Sequence.advance_by(65536, 1),
) {
    (Ok(3), Ok(42), Ok(9), Err(OutOfRange)) => Bool.True
    _ => Bool.False
}

expect {
    first = Sequence.receive(Sequence.initial, 100)
    !Sequence.is_duplicate(Sequence.initial, 0)
        and Sequence.is_duplicate(first.state, 100)
        and !Sequence.is_duplicate(first.state, 101)
        and !Sequence.is_duplicate(first.state, 65536)
}
