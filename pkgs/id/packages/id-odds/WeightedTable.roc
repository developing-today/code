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

    ## Select from a precomputed Table without rebuilding bucket intervals.
    ## Refuses tickets outside the table instead of reducing them modulo its total.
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

    ## Return the total weight across all buckets in a precomputed table.
    total_weight : Table -> U64
    total_weight = |table| table.total

    ## Return whether a ticket falls within [0, table.total).
    contains_ticket : Table, U64 -> Bool
    contains_ticket = |table, ticket| ticket < table.total

    ## Return the individual weight of the bucket at index, or Outside if out of bounds.
    weight_of : Table, U64 -> Try(U64, Failure)
    weight_of = |table, index| match List.get(table.buckets, index) {
        Ok(bucket) => Ok(bucket.end - bucket.start)
        Err(_) => Err(Failure.Outside)
    }

    ## Count buckets with strictly positive weight.
    nonzero_count : Table -> U64
    nonzero_count = |table| List.fold(table.buckets, 0.U64, |acc, bucket| {
        if bucket.end > bucket.start { acc + 1 } else { acc }
    })
}
