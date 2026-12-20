import odds.WeightedTable

WeightedConsumer := {}.{}

expect match WeightedTable.layout([0, 3, 0, 2, 0]) {
    Ok(table) => table.total == 5 and
        List.map(table.buckets, |bucket| (bucket.index, bucket.start, bucket.end)) ==
            [(0, 0, 0), (1, 0, 3), (2, 3, 3), (3, 3, 5), (4, 5, 5)]
    _ => Bool.False
}

expect match (WeightedTable.select([0, 3, 0, 2, 0], 0), WeightedTable.select([0, 3, 0, 2, 0], 2),
    WeightedTable.select([0, 3, 0, 2, 0], 3), WeightedTable.select([0, 3, 0, 2, 0], 4),
    WeightedTable.select([0, 3, 0, 2, 0], 5)) {
    (Ok(1), Ok(1), Ok(3), Ok(3), Err(WeightedTable.Failure.Outside)) => Bool.True
    _ => Bool.False
}

expect match (WeightedTable.layout([]), WeightedTable.layout([0, 0]),
    WeightedTable.layout(List.repeat(1, 129)), WeightedTable.select(List.repeat(1, 128), 127)) {
    (Err(WeightedTable.Failure.InvalidCount), Err(WeightedTable.Failure.NoWeight),
        Err(WeightedTable.Failure.InvalidCount), Ok(127)) => Bool.True
    _ => Bool.False
}

expect match (WeightedTable.layout([18446744073709551615, 1]),
    WeightedTable.layout([18446744073709551614, 1, 0]),
    WeightedTable.select([18446744073709551614, 1, 0], 18446744073709551614),
    WeightedTable.select([18446744073709551614, 1, 0], 18446744073709551615)) {
    (Err(WeightedTable.Failure.WeightOverflow), Ok(table), Ok(1), Err(WeightedTable.Failure.Outside)) =>
        table.total == 18446744073709551615
    _ => Bool.False
}

expect {
    weights = [1, 2, 3, 4]
    List.map([0.U64, 1, 2, 3, 4, 5, 6, 7, 8, 9], |ticket| match WeightedTable.select(weights, ticket) {
        Ok(index) => index
        Err(_) => 99
    }) == [0, 1, 1, 2, 2, 2, 3, 3, 3, 3]
}

expect match WeightedTable.layout([0, 3, 0, 2, 0]) {
    Ok(table) =>
        WeightedTable.total_weight(table) == 5
            and WeightedTable.nonzero_count(table) == 2
            and WeightedTable.contains_ticket(table, 0)
            and WeightedTable.contains_ticket(table, 4)
            and !WeightedTable.contains_ticket(table, 5)
            and match (
                WeightedTable.select_from(table, 0),
                WeightedTable.select_from(table, 2),
                WeightedTable.select_from(table, 3),
                WeightedTable.select_from(table, 5),
                WeightedTable.weight_of(table, 0),
                WeightedTable.weight_of(table, 1),
                WeightedTable.weight_of(table, 3),
                WeightedTable.weight_of(table, 5),
            ) {
                (Ok(1), Ok(1), Ok(3), Err(WeightedTable.Failure.Outside),
                    Ok(0), Ok(3), Ok(2), Err(WeightedTable.Failure.Outside)) => Bool.True
                _ => Bool.False
            }
    Err(_) => Bool.False
}
