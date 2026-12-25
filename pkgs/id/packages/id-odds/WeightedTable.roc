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

    ## Refuses tickets outside the table instead of reducing them modulo its total.
    select : List(U64), U64 -> Try(U64, Failure)
    select = |weights, ticket| match layout(weights) {
        Err(reason) => Err(reason)
        Ok(table) => lookup_ticket(table, ticket)
    }

    BatchFailure := [TooManyTickets, InvalidWeights(Failure)].{}

    ## Resolve up to 128 tickets against one checked layout, in input order.
    ## A bad ticket has its own Outside result and does not discard its peers.
    select_many : List(U64), List(U64) -> Try(List(Try(U64, Failure)), BatchFailure)
    select_many = |weights, tickets| {
        if List.len(tickets) > 128 { Err(BatchFailure.TooManyTickets) }
        else match layout(weights) {
            Err(reason) => Err(BatchFailure.InvalidWeights(reason))
            Ok(table) => Ok(List.map(tickets, |ticket| lookup_ticket(table, ticket)))
        }
    }

    lookup_ticket : Table, U64 -> Try(U64, Failure)
    lookup_ticket = |table, ticket| {
        if ticket >= table.total { Err(Failure.Outside) }
        else { List.fold_until(table.buckets, Err(Failure.Outside), |state, bucket| {
            if ticket >= bucket.start and ticket < bucket.end { Break(Ok(bucket.index)) }
            else { Continue(state) }
        }) }
    }
}
