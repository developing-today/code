import widgets.AuctionTicker

AuctionConsumer := {}.{}

expect match AuctionTicker.project(AuctionTicker.Phase.Open,
    [{ id: "a", amount: 3 }, { id: "b", amount: 5 }, { id: "c", amount: 5 }]) {
    Ok(panel) => match (panel.phase, panel.lead) {
        (AuctionTicker.Phase.Open, AuctionTicker.Lead.Leading(winner)) =>
            winner.id == "b" and winner.amount == 5 and panel.count == 3
                and List.map(panel.rows, |row| row.id) == ["a", "b", "c"]
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match AuctionTicker.project(AuctionTicker.Phase.Closed, []) {
    Ok(panel) => match (panel.phase, panel.lead) {
        (AuctionTicker.Phase.Closed, AuctionTicker.Lead.NoOffers) => List.is_empty(panel.rows) and panel.count == 0
        _ => Bool.False
    }
    Err(_) => Bool.False
}

expect match (
    AuctionTicker.project(AuctionTicker.Phase.Open, [{ id: "", amount: 1 }]),
    AuctionTicker.project(AuctionTicker.Phase.Open, [{ id: "x", amount: 0 }]),
    AuctionTicker.project(AuctionTicker.Phase.Open, [{ id: "x", amount: 2 }, { id: "x", amount: 8 }]),
    AuctionTicker.project(AuctionTicker.Phase.Open, List.repeat({ id: "x", amount: 1 }, 65)),
) {
    (Err(AuctionTicker.Failure.BadRow), Err(AuctionTicker.Failure.BadRow),
        Err(AuctionTicker.Failure.DuplicateId), Err(AuctionTicker.Failure.TooManyRows)) => Bool.True
    _ => Bool.False
}
