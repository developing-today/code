import widgets.TradeReview

TradeConsumer := {}.{}

lamp : TradeReview.Line
lamp = { item: "lamp", units: 1 }
herb : TradeReview.Line
herb = { item: "herb", units: 2 }
water : TradeReview.Line
water = { item: "water", units: 3 }

offer : TradeReview.Offer
offer = { trade_id: "stall-7", revision: 4, give: [lamp, herb], receive: [water] }

expect match TradeReview.review(offer) {
    Ok(seen) => match (TradeReview.confirm(seen, offer), TradeReview.confirm(seen, { ..offer, give: [herb, lamp] })) {
        (Ok(_), Ok(_)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match TradeReview.review(offer) {
    Ok(seen) => match (TradeReview.confirm(seen, { ..offer, trade_id: "stall-8" }),
        TradeReview.confirm(seen, { ..offer, revision: 5 })) {
        (Err(TradeReview.Failure.ChangedOffer), Err(TradeReview.Failure.ChangedOffer)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match TradeReview.review(offer) {
    Ok(seen) => match (TradeReview.confirm(seen, { ..offer, give: offer.receive, receive: offer.give }),
        TradeReview.confirm(seen, { ..offer, receive: [{ ..water, units: 2 }] }),
        TradeReview.confirm(seen, { ..offer, give: [lamp] })) {
        (Err(TradeReview.Failure.ChangedOffer), Err(TradeReview.Failure.ChangedOffer),
            Err(TradeReview.Failure.ChangedOffer)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect match (TradeReview.review({ ..offer, trade_id: " " }), TradeReview.review({ ..offer, give: [] }),
    TradeReview.review({ ..offer, give: List.repeat(lamp, 17) })) {
    (Err(TradeReview.Failure.BadTradeId), Err(TradeReview.Failure.EmptySide),
        Err(TradeReview.Failure.TooManyItems)) => Bool.True
    _ => Bool.False
}

expect match TradeReview.review(offer) {
    Ok(seen) => match (TradeReview.confirm(seen, { ..offer, give: [lamp, lamp] }),
        TradeReview.confirm(seen, { ..offer, receive: [{ ..water, units: 0 }] }),
        TradeReview.confirm(seen, { ..offer, receive: [{ ..water, units: 1000 }] })) {
        (Err(TradeReview.Failure.DuplicateItem), Err(TradeReview.Failure.BadLine),
            Err(TradeReview.Failure.BadLine)) => Bool.True
        _ => Bool.False
    }
    _ => Bool.False
}

expect {
    lots = List.map_with_index(List.repeat(0.U8, 16), |_, index| { ..lamp, item: U64.to_str(index), units: 999 })
    full = { ..offer, give: lots }
    match TradeReview.review(full) {
        Ok(seen) => match TradeReview.confirm(seen, full) {
            Ok(_) => Bool.True
            _ => Bool.False
        }
        _ => Bool.False
    }
}
