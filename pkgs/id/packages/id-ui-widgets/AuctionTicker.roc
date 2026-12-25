## Display-only ticker for fictional game inventory auctions.
AuctionTicker := {}.{
    Phase := [Open, Closed].{}
    Row := { id : Str, amount : U64 }.{}
    Lead := [NoOffers, Leading(Row)].{}
    Panel := { phase : Phase, rows : List(Row), lead : Lead, count : U64 }.{}
    Failure := [TooManyRows, BadRow, DuplicateId].{}

    ## Keep supplied row order. Equal amounts keep the earlier leading row.
    ## The host chooses visible rows and owns all pricing and exchange rules.
    project : Phase, List(Row) -> Try(Panel, Failure)
    project = |phase, rows| {
        count = List.len(rows)
        if count > 64 { Err(Failure.TooManyRows) }
        else if List.any(rows, |row| row.amount == 0 or Str.count_utf8_bytes(row.id) == 0 or Str.count_utf8_bytes(row.id) > 64) {
            Err(Failure.BadRow)
        } else {
            ids = List.fold(rows, Dict.empty(), |seen, row| Dict.insert(seen, row.id, Bool.True))
            if Dict.len(ids) != count { Err(Failure.DuplicateId) }
            else {
                lead = List.fold(rows, Lead.NoOffers, |prior, row| match prior {
                    Lead.NoOffers => Lead.Leading(row)
                    Lead.Leading(best) => if row.amount > best.amount { Lead.Leading(row) } else { prior }
                })
                Ok({ phase, rows, lead, count })
            }
        }
    }

    ## Every visible row with the leading amount, in the original order.
    ## Display ties only; the host still decides the outcome.
    leading_rows : Panel -> List(Row)
    leading_rows = |panel| match panel.lead {
        Lead.NoOffers => []
        Lead.Leading(first) => List.keep_if(panel.rows, |row| row.amount == first.amount)
    }
}
