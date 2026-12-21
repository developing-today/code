## Review of fictional inventory terms, not a payment or transfer engine.
TradeReview := {}.{
    Line := { item : Str, units : U64 }.{}
    Offer := { trade_id : Str, revision : U64, give : List(Line), receive : List(Line) }.{}
    Review := { reviewed : Offer }.{}
    Failure := [BadTradeId, EmptySide, TooManyItems, BadLine, DuplicateItem, ChangedOffer].{}

    review : Offer -> Try(Review, Failure)
    review = |offer| match validate(offer) {
        Ok(_) => Ok({ reviewed: offer })
        Err(reason) => Err(reason)
    }

    ## Accept reorder-only display changes, but not an offer, revision, side
    ## or quantity change. The host still owns transaction and actor checks.
    confirm : Review, Offer -> Try({}, Failure)
    confirm = |old, current| match (validate(old.reviewed), validate(current)) {
        (Err(reason), _) => Err(reason)
        (_, Err(reason)) => Err(reason)
        (Ok(_), Ok(_)) => {
            viewed = old.reviewed
            if viewed.trade_id == current.trade_id and viewed.revision == current.revision and
                same_side(viewed.give, current.give) and same_side(viewed.receive, current.receive) {
                Ok({})
            } else { Err(Failure.ChangedOffer) }
        }
    }

    ## Sum unit quantities across one side of an offer.
    total_units : List(Line) -> U64
    total_units = |lines| List.fold(lines, 0, |total, line| total + line.units)

    ## Total units offered on the give side.
    give_units : Offer -> U64
    give_units = |offer| total_units(offer.give)

    ## Total units offered on the receive side.
    receive_units : Offer -> U64
    receive_units = |offer| total_units(offer.receive)

    ## Total distinct line items across both sides of an offer.
    line_count : Offer -> U64
    line_count = |offer| List.len(offer.give) + List.len(offer.receive)

    ## Total boolean predicate for whether current matches a previously reviewed offer.
    matches : Review, Offer -> Bool
    matches = |old, current| match confirm(old, current) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

valid_id : Str -> Bool
valid_id = |id| List.len(Str.to_utf8(id)) <= 48 and Str.trim(id) != ""

validate : TradeReview.Offer -> Try({}, TradeReview.Failure)
validate = |offer| {
    if !valid_id(offer.trade_id) { Err(TradeReview.Failure.BadTradeId) }
    else { match validate_side(offer.give) {
        Err(reason) => Err(reason)
        Ok(_) => validate_side(offer.receive)
    } }
}

validate_side : List(TradeReview.Line) -> Try({}, TradeReview.Failure)
validate_side = |lines| {
    size = List.len(lines)
    if size == 0 { Err(TradeReview.Failure.EmptySide) }
    else if size > 16 { Err(TradeReview.Failure.TooManyItems) }
    else if List.any(lines, |line| !valid_id(line.item) or line.units == 0 or line.units > 999) {
        Err(TradeReview.Failure.BadLine)
    } else {
        ids = List.fold(lines, Dict.empty(), |seen, line| Dict.insert(seen, line.item, Bool.True))
        if Dict.len(ids) != size { Err(TradeReview.Failure.DuplicateItem) } else { Ok({}) }
    }
}

same_side : List(TradeReview.Line), List(TradeReview.Line) -> Bool
same_side = |reviewed, current| List.len(reviewed) == List.len(current) and
    List.all(reviewed, |a| List.any(current, |b| a.item == b.item and a.units == b.units))

expect {
    offer = {
        trade_id: "trade-42",
        revision: 3,
        give: [{ item: "ore", units: 4 }, { item: "wood", units: 2 }],
        receive: [{ item: "gem", units: 1 }],
    }
    reordered = {
        ..offer,
        give: [{ item: "wood", units: 2 }, { item: "ore", units: 4 }],
    }
    match TradeReview.review(offer) {
        Err(_) => Bool.False
        Ok(reviewed) =>
            TradeReview.matches(reviewed, reordered)
                and TradeReview.give_units(offer) == 6
                and TradeReview.receive_units(offer) == 1
                and TradeReview.line_count(offer) == 3
    }
}

expect {
    offer = {
        trade_id: "trade-42",
        revision: 1,
        give: [{ item: "ore", units: 4 }],
        receive: [{ item: "gem", units: 1 }],
    }
    bumped = { ..offer, revision: 2 }
    empty_side = { ..offer, give: [] }
    dup_item = { ..offer, give: [{ item: "ore", units: 2 }, { item: "ore", units: 3 }] }
    reviewed = TradeReview.review(offer) ?? crash "valid offer"
    match (
        TradeReview.confirm(reviewed, bumped),
        TradeReview.review(empty_side),
        TradeReview.review(dup_item),
    ) {
        (Err(TradeReview.Failure.ChangedOffer), Err(TradeReview.Failure.EmptySide), Err(TradeReview.Failure.DuplicateItem)) =>
            !TradeReview.matches(reviewed, bumped)
        _ => Bool.False
    }
}
