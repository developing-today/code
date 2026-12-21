## Deterministic integer reward table; the caller supplies the ticket.
WeightedTable := {}.{
    Bucket := { index : U64, start : U64, end : U64 }.{}
    Table := { buckets : List(Bucket), total : U64 }.{}
    Failure := [InvalidCount, WeightOverflow, NoWeight, Outside].{}

    ## Half-open intervals in input order. A zero-weight entry has an
    ## empty interval and never receives a ticket.
    layout : List(U64) -> Try(Table, Failure)
    layout = |weights| {
        if List.len(weights) == 0 or List.len(weights) > 128 { Err(Failure.InvalidCount) }
        else {
            result = List.fold_with_index(weights, Ok({ buckets: [], total: 0 }), |state, weight, index| match state {
                Err(reason) => Err(reason)
                Ok(table) => {
                    if weight > 18446744073709551615 - table.total { Err(Failure.WeightOverflow) }
                    else {
                        end = table.total + weight
                        bucket : Bucket
                        bucket = { index, start: table.total, end }
                        Ok({ buckets: List.append(table.buckets, bucket), total: end })
                    }
                }
            })
            match result {
                Err(reason) => Err(reason)
                Ok(table) => if table.total == 0 { Err(Failure.NoWeight) } else { Ok(table) }
            }
        }
    }

    ## Select the bucket index for a ticket using a pre-built table without re-validating weights.
    select_from : Table, U64 -> Try(U64, Failure)
    select_from = |table, ticket| {
        if ticket >= table.total { Err(Failure.Outside) }
        else { List.fold_until(table.buckets, Err(Failure.Outside), |state, bucket| {
            if ticket >= bucket.start and ticket < bucket.end { Break(Ok(bucket.index)) }
            else { Continue(state) }
        }) }
    }

    ## Refuses tickets outside the table instead of reducing them modulo its total.
    select : List(U64), U64 -> Try(U64, Failure)
    select = |weights, ticket| match layout(weights) {
        Err(reason) => Err(reason)
        Ok(table) => select_from(table, ticket)
    }

    ## Width of a single bucket interval (0 for empty or inverted bounds).
    bucket_weight : Bucket -> U64
    bucket_weight = |bucket| if bucket.end >= bucket.start { bucket.end - bucket.start } else { 0 }

    ## Count of buckets with strictly positive weight.
    non_zero_count : Table -> U64
    non_zero_count = |table| List.fold(table.buckets, 0.U64, |count, bucket| {
        if bucket.end > bucket.start { count + 1 } else { count }
    })
}


expect match WeightedTable.layout([0, 3, 0, 2, 0]) {
    Ok(table) =>
        WeightedTable.non_zero_count(table) == 2
            and WeightedTable.select_from(table, 0) == Ok(1)
            and WeightedTable.select_from(table, 2) == Ok(1)
            and WeightedTable.select_from(table, 3) == Ok(3)
            and WeightedTable.select_from(table, 4) == Ok(3)
            and WeightedTable.select_from(table, 5) == Err(WeightedTable.Failure.Outside)
    Err(_) => Bool.False
}

expect {
    empty_bucket : WeightedTable.Bucket
    empty_bucket = { index: 0, start: 3, end: 3 }
    positive_bucket : WeightedTable.Bucket
    positive_bucket = { index: 1, start: 3, end: 8 }
    inverted_bucket : WeightedTable.Bucket
    inverted_bucket = { index: 2, start: 9, end: 4 }
    WeightedTable.bucket_weight(empty_bucket) == 0
        and WeightedTable.bucket_weight(positive_bucket) == 5
        and WeightedTable.bucket_weight(inverted_bucket) == 0
}
