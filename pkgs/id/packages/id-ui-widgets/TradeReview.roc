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
