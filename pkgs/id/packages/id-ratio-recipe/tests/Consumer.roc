import ratios.Batch

Consumer := {}.{}

expect match (
    Batch.allocate([1, 1, 1], 2),
    Batch.allocate([1, 1, 5], 5),
    Batch.allocate([0, 2, 1, 0], 5),
    Batch.allocate([1, 0], 0),
) {
    (Ok([1, 1, 0]), Ok([1, 1, 3]), Ok([0, 3, 2, 0]), Ok([0, 0])) => Bool.True
    _ => Bool.False
}

expect match (
    Batch.allocate([], 5),
    Batch.allocate([0, 0], 0),
    Batch.allocate(List.repeat(1, 65), 5),
    Batch.allocate([18446744073709551615, 1], 3),
    Batch.allocate([18446744073709551615], 2),
    Batch.allocate([1], 18446744073709551615),
) {
    (Err(Batch.Failure.NoPositiveWeight), Err(Batch.Failure.NoPositiveWeight),
        Err(Batch.Failure.TooManyParts), Err(Batch.Failure.Overflow),
        Err(Batch.Failure.Overflow), Ok([18446744073709551615])) => Bool.True
    _ => Bool.False
}

expect {
    vectors = [[1, 3, 5], [0, 9, 1], [12, 18, 0, 3], [1, 1, 1], List.repeat(1, 64)]
    counts = List.map_with_index(List.repeat(0.U64, 65), |_, i| i)
    List.all(vectors, |weights| {
        sum = List.fold(weights, 0, |a, b| a + b)
        List.all(counts, |units| match Batch.allocate(weights, units) {
            Err(_) => Bool.False
            Ok(out) =>
                List.len(out) == List.len(weights) and List.fold(out, 0, |a, b| a + b) == units
                and List.all(List.map_with_index(out, |whole, index| {
                    weight = List.get(weights, index) ?? 0
                    floor = weight * units / sum
                    whole == floor or (weight != 0 and whole == floor + 1)
                }), |holds| holds)
        })
    })
}

expect {
    largest : U64
    largest = 18_446_744_073_709_551_615
    match (
        Batch.allocate([largest, largest, 0], 3),
        Batch.allocate_reduced([largest, largest, 0], 3),
        Batch.allocate_reduced([largest, 0, largest / 3], 8),
        Batch.allocate_reduced([largest, 1], 3),
    ) {
        (Err(Batch.Failure.Overflow), Ok([2, 1, 0]), Ok([6, 0, 2]), Err(Batch.Failure.Overflow)) => Bool.True
        _ => Bool.False
    }
}

expect {
    base : List(U64)
    base = [0, 2, 2, 3]
    units = List.map_with_index(List.repeat(0.U64, 40), |_, i| i)
    List.all([1.U64, 3, 70], |factor|
        List.all(units, |n| match (Batch.allocate(base, n), Batch.allocate_reduced(List.map(base, |w| w * factor), n)) {
            (Ok(expected), Ok(actual)) => actual == expected
            _ => Bool.False
        })
    )
}

expect match (Batch.allocate_reduced([], 9), Batch.allocate_reduced([0, 0], 0), Batch.allocate_reduced(List.repeat(0, 65), 0)) {
    (Err(Batch.Failure.NoPositiveWeight), Err(Batch.Failure.NoPositiveWeight), Err(Batch.Failure.TooManyParts)) => Bool.True
    _ => Bool.False
}
