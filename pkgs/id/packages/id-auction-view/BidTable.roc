## Presents an already-authoritative snapshot. Does not accept or settle bids.
BidTable := {}.{
    Bid := { id : Str, label : Str, amount : U64, sequence : U64 }.{}
    Row := { bid : Bid, rank : U64, leading : Bool }.{}
    Page := { rows : List(Row), total : U64, more : Bool }.{}
    Failure := [TooManyBids, BadBid, DuplicateId, DuplicateSequence, BadLimit].{}

    ## High prices lead. An equal amount goes to the earlier receipt sequence.
    ## Maximum 64 entries; page size 1–32. Offsets after the end return no rows.
    project : List(Bid), U64, U64 -> Try(Page, Failure)
    project = |bids, offset, limit| {
        size = List.len(bids)
        if limit == 0 or limit > 32 { Err(Failure.BadLimit) }
        else if size > 64 { Err(Failure.TooManyBids) }
        else if List.any(bids, |bid| bid.amount == 0 or !valid_text(bid.id, 48) or !valid_text(bid.label, 120)) {
            Err(Failure.BadBid)
        } else {
            ids = List.fold(bids, Dict.empty(), |seen, bid| Dict.insert(seen, bid.id, Bool.True))
            sequences = List.fold(bids, Dict.empty(), |seen, bid| Dict.insert(seen, bid.sequence, Bool.True))
            if Dict.len(ids) != size { Err(Failure.DuplicateId) }
            else if Dict.len(sequences) != size { Err(Failure.DuplicateSequence) }
            else if offset >= size { Ok({ rows: [], total: size, more: Bool.False }) }
            else {
                ordered = List.fold(bids, [], |current, bid| insert_bid(current, bid))
                selected = List.take_first(List.drop_first(ordered, offset), limit)
                rows = List.map_with_index(selected, |bid, index| {
                    rank = offset + index + 1
                    { bid, rank, leading: rank == 1 }
                })
                Ok({ rows, total: size, more: size - offset > limit })
            }
        }
    }
}

valid_text : Str, U64 -> Bool
valid_text = |value, cap| Str.trim(value) != "" and List.len(Str.to_utf8(value)) <= cap

precedes : BidTable.Bid, BidTable.Bid -> Bool
precedes = |a, b| a.amount > b.amount or (a.amount == b.amount and a.sequence < b.sequence)

insert_bid : List(BidTable.Bid), BidTable.Bid -> List(BidTable.Bid)
insert_bid = |ordered, bid| {
    joined = List.fold(ordered, { rows: [], inserted: Bool.False }, |acc, existing|
        if !acc.inserted and precedes(bid, existing) {
            { rows: List.append(List.append(acc.rows, bid), existing), inserted: Bool.True }
        } else { { ..acc, rows: List.append(acc.rows, existing) } })
    if joined.inserted { joined.rows } else { List.append(joined.rows, bid) }
}
