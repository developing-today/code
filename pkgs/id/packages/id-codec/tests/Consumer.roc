import codec.Rle

Consumer := {}.{}

expect match Rle.encode([0, 0, 255, 255, 0], 5) {
    Ok(runs) => List.map(runs, |r| (r.value, r.count)) == [(0, 2), (255, 2), (0, 1)]
    _ => Bool.False
}

expect {
    samples = List.map_with_index(List.repeat(0.U64, 130), |_, length|
        List.map_with_index(List.repeat(0.U8, length), |_, index| U64.to_u8_wrap((index / 3 + length) % 7))
    )
    List.all(samples, |bytes| match Rle.encode(bytes, List.len(bytes)) {
        Err(_) => Bool.False
        Ok(runs) => match Rle.decode(runs, List.len(bytes)) {
            Err(_) => Bool.False
            Ok(roundtrip) => roundtrip == bytes
        }
    })
}

expect match (
    Rle.decode([{ value: 1, count: 2 }, { value: 1, count: 1 }], 3),
    Rle.decode([{ value: 1, count: 1 }, { value: 5, count: 0 }], 4),
    Rle.decode([{ value: 2, count: 18446744073709551615 }], 18446744073709551615),
    Rle.encode([1], 0),
) {
    (Ok([1, 1, 1]), Err(EmptyRun), Err(OverByteBudget), Err(OverByteBudget)) => Bool.True
    _ => Bool.False
}

expect match (
    Rle.decode([{ value: 0, count: 65536 }], 65536),
    Rle.decode([{ value: 0, count: 65537 }], 65537),
    Rle.decode([{ value: 1, count: 5 }, { value: 2, count: 4 }], 8),
    Rle.decode([], 0),
) {
    (Ok(exact), Err(OverByteBudget), Err(OverByteBudget), Ok([])) => List.len(exact) == 65536
    _ => Bool.False
}

expect match Rle.normalize([
    { value: 2, count: 2 }, { value: 2, count: 3 }, { value: 7, count: 1 }, { value: 2, count: 1 },
], 7) {
    Ok([{ value: 2, count: 5 }, { value: 7, count: 1 }, { value: 2, count: 1 }]) => Bool.True
    _ => Bool.False
}

expect match (
    Rle.normalize([], 0),
    Rle.normalize([{ value: 4, count: 0 }], 1),
    Rle.normalize([{ value: 1, count: 32768 }, { value: 1, count: 32768 }], 100000),
    Rle.normalize([{ value: 1, count: 65536 }, { value: 1, count: 1 }], 100000),
    Rle.normalize([{ value: 1, count: 2 }, { value: 1, count: 2 }], 3),
) {
    (Ok([]), Err(Rle.Failure.EmptyRun), Ok([{ value: 1, count: 65536 }]),
     Err(Rle.Failure.OverByteBudget), Err(Rle.Failure.OverByteBudget)) => Bool.True
    _ => Bool.False
}
