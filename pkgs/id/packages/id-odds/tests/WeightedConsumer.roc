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

expect match (
    WeightedTable.select_many([3, 0, 2], [4, 0, 5, 3, 4]),
    WeightedTable.select_many([3, 0, 2], []),
    WeightedTable.select_many([0], []),
    WeightedTable.select_many([1], List.repeat(0, 129)),
    WeightedTable.select_many([1], List.repeat(0, 128)),
    WeightedTable.select_many([18446744073709551615, 1], [0]),
) {
    (Ok([Ok(2), Ok(0), Err(WeightedTable.Failure.Outside), Ok(2), Ok(2)]), Ok([]),
        Err(WeightedTable.BatchFailure.InvalidWeights(WeightedTable.Failure.NoWeight)),
        Err(WeightedTable.BatchFailure.TooManyTickets), Ok(at_cap),
        Err(WeightedTable.BatchFailure.InvalidWeights(WeightedTable.Failure.WeightOverflow))) =>
        List.len(at_cap) == 128 and List.all(at_cap, |entry| match entry {
            Ok(0) => Bool.True
            _ => Bool.False
        })
    _ => Bool.False
}

expect {
    weights4 = [0.U64, 1, 2, 3]
    tickets = [8.U64, 2, 1, 3, 7, 4, 6, 5, 0, 9, 2, 10]
    List.all(weights4, |first_weight| List.all(weights4, |second_weight| List.all(weights4, |third_weight| {
        expanded = List.concat(
            List.repeat(0.U64, first_weight),
            List.concat(List.repeat(1.U64, second_weight), List.repeat(2.U64, third_weight)),
        )
        match WeightedTable.select_many([first_weight, second_weight, third_weight], tickets) {
            Err(WeightedTable.BatchFailure.InvalidWeights(WeightedTable.Failure.NoWeight)) => List.is_empty(expanded)
            Ok(actual) => !List.is_empty(expanded)
                and List.len(actual) == List.len(tickets)
                and List.all(List.map_with_index(tickets, |ticket, offset| match (
                    List.get(expanded, ticket), List.get(actual, offset),
                ) {
                    (Ok(expected_entry), Ok(Ok(picked_entry))) => expected_entry == picked_entry
                    (Err(_), Ok(Err(WeightedTable.Failure.Outside))) => Bool.True
                    _ => Bool.False
                }), |passes| passes)
            _ => Bool.False
        }
    })))
}
