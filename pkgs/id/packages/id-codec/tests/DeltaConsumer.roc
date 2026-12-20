import codec.FrameDelta

DeltaConsumer := {}.{}

no_edits : List(U8), List(U8), U64 -> Bool
no_edits = |old, next, limit| match FrameDelta.between(old, next, limit) {
    Ok(edits) => List.len(edits) == 0
    Err(_) => Bool.False
}

applies : List(U8), List(FrameDelta.Edit), U64, List(U8) -> Bool
applies = |old, edits, limit, expected| match FrameDelta.apply(old, edits, limit) {
    Ok(next) => next == expected
    Err(_) => Bool.False
}

expect no_edits([], [], 0)
expect no_edits([1, 2, 3], [1, 2, 3], 3)
expect applies([1, 2, 3], [], 3, [1, 2, 3])
expect {
    old = [3.U8, 5, 7, 9]
    next = [0.U8, 5, 10, 255]
    match FrameDelta.between(old, next, 4) {
        Ok(edits) => List.map(edits, |e| e.index) == [0, 2, 3] and applies(old, edits, 4, next)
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
        Err(FrameDelta.Failure.OverBudget) => applies(exact, [{ index: 4095, byte: 1 }], 10000,
            List.append(List.take_first(exact, 4095), 1))
        _ => Bool.False
    }
}
