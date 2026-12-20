import codec.FrameDelta

DeltaConsumer := {}.{}

expect FrameDelta.between([], [], 0) == Ok([])
expect FrameDelta.between([1, 2, 3], [1, 2, 3], 3) == Ok([])
expect FrameDelta.apply([1, 2, 3], [], 3) == Ok([1, 2, 3])
expect {
    old = [3.U8, 5, 7, 9]
    next = [0.U8, 5, 10, 255]
    match FrameDelta.between(old, next, 4) {
        Ok(edits) => List.map(edits, |e| e.index) == [0, 2, 3] and FrameDelta.apply(old, edits, 4) == Ok(next)
        _ => Bool.False
    }
}
expect match FrameDelta.between([0], [0, 1], 2) {
    Err(FrameDelta.Failure.LengthMismatch) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.between([0, 1], [0, 1], 1) {
    Err(FrameDelta.Failure.OverBudget) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.apply([0, 1], [{ index: 0, byte: 7 }, { index: 0, byte: 8 }], 2) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.apply([0, 1], [{ index: 1, byte: 7 }, { index: 0, byte: 8 }], 2) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match (FrameDelta.apply([0, 1], [{ index: 2, byte: 7 }], 2),
    FrameDelta.apply([0, 1], [{ index: 1, byte: 1 }], 2)) {
    (Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.Malformed)) => Bool.True
    _ => Bool.False
}
expect {
    exact = List.repeat(0.U8, 4096)
    above = List.append(exact, 0)
    match FrameDelta.between(above, above, 10000) {
        Err(FrameDelta.Failure.OverBudget) => FrameDelta.apply(exact, [{ index: 4095, byte: 1 }], 10000)
            == Ok(List.append(List.take_first(exact, 4095), 1))
        _ => Bool.False
    }
}
