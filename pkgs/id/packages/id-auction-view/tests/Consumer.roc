import auction.BidTable

Consumer := {}.{}

a : BidTable.Bid
a = { id: "a", label: "Blue Cart", amount: 100, sequence: 1 }

b : BidTable.Bid
b = { id: "b", label: "Oak Guild", amount: 150, sequence: 2 }

c : BidTable.Bid
c = { id: "c", label: "Red Loom", amount: 150, sequence: 3 }

expect match BidTable.project([], 0, 4) {
    Ok(page) => page.total == 0 and !page.more and List.len(page.rows) == 0
    _ => Bool.False
}

expect match BidTable.project([c, a, b], 0, 3) {
    Ok(page) => List.map(page.rows, |row| row.bid.id) == ["b", "c", "a"]
        and List.map(page.rows, |row| row.leading) == [Bool.True, Bool.False, Bool.False]
    _ => Bool.False
}

expect match BidTable.project([c, a, b], 1, 1) {
    Ok(page) => match page.rows {
        [row] => row.rank == 2 and row.bid.id == "c" and !row.leading and page.more and page.total == 3
        _ => Bool.False
    }
    _ => Bool.False
}

expect match BidTable.project([a], 18446744073709551615, 32) {
    Ok(page) => !page.more and page.total == 1 and List.len(page.rows) == 0
    _ => Bool.False
}

expect match (BidTable.project([a], 0, 0), BidTable.project([a], 0, 33)) {
    (Err(BidTable.Failure.BadLimit), Err(BidTable.Failure.BadLimit)) => Bool.True
    _ => Bool.False
}

expect match (BidTable.project([a, { ..b, id: "a" }], 0, 1),
    BidTable.project([a, { ..b, sequence: 1 }], 0, 1)) {
    (Err(BidTable.Failure.DuplicateId), Err(BidTable.Failure.DuplicateSequence)) => Bool.True
    _ => Bool.False
}

expect match (BidTable.project([{ ..a, amount: 0 }], 0, 1), BidTable.project([{ ..a, label: "   " }], 0, 1)) {
    (Err(BidTable.Failure.BadBid), Err(BidTable.Failure.BadBid)) => Bool.True
    _ => Bool.False
}

expect match BidTable.project(List.repeat(a, 65), 0, 1) {
    Err(BidTable.Failure.TooManyBids) => Bool.True
    _ => Bool.False
}
