## Review of fictional inventory terms, not a payment or transfer engine.
TradeReview := {}.{
    Line := { item : Str, units : U64 }.{}
    Offer := { trade_id : Str, revision : U64, give : List(Line), receive : List(Line) }.{}
    Review := { reviewed : Offer }.{}
    Failure := [BadTradeId, EmptySide, TooManyItems, BadLine, DuplicateItem, ChangedOffer].{}

    ## Maximum UTF-8 byte length for trade and item IDs.
    max_id_bytes : U64
    max_id_bytes = 48

    ## Maximum distinct line items allowed per side of a trade offer.
    max_items_per_side : U64
    max_items_per_side = 16

    ## Maximum unit quantity allowed on a single trade line.
    max_units_per_line : U64
    max_units_per_line = 999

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

    Change := { item : Str, previous : U64, current : U64 }.{}
    Difference := { revision_changed : Bool, give : List(Change), receive : List(Change) }.{}

    ## Explain a revised offer without authorizing or applying it. A zero
    ## quantity means absence. Ignore display-only reorderings.
    difference : Review, Offer -> Try(Difference, Failure)
    difference = |old, current| match (validate(old.reviewed), validate(current)) {
        (Err(reason), _) => Err(reason)
        (_, Err(reason)) => Err(reason)
        (Ok(_), Ok(_)) => {
            viewed = old.reviewed
            if viewed.trade_id != current.trade_id { Err(Failure.ChangedOffer) }
            else { Ok({ revision_changed: viewed.revision != current.revision,
                give: side_difference(viewed.give, current.give), receive: side_difference(viewed.receive, current.receive) }) }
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

    ## Whether a computed offer difference has neither a revision bump nor line changes.
    is_unchanged : Difference -> Bool
    is_unchanged = |diff| !diff.revision_changed and List.is_empty(diff.give) and List.is_empty(diff.receive)

    ## Total number of line item differences across both sides of a Difference.
    change_count : Difference -> U64
    change_count = |diff| List.len(diff.give) + List.len(diff.receive)

    ## Whether either side of a Difference contains at least one line change.
    has_side_changes : Difference -> Bool
    has_side_changes = |diff| !List.is_empty(diff.give) or !List.is_empty(diff.receive)

    ## Whether a Change represents an item newly added to a side.
    is_added : Change -> Bool
    is_added = |change| change.previous == 0 and change.current > 0

    ## Whether a Change represents an item completely removed from a side.
    is_removed : Change -> Bool
    is_removed = |change| change.previous > 0 and change.current == 0

    ## Look up a line item by item ID on one side of a trade offer.
    find_line : List(Line), Str -> Try(Line, [NotFound])
    find_line = |lines, item_id| match List.find_first(lines, |line| line.item == item_id) {
        Ok(line) => Ok(line)
        Err(_) => Err(NotFound)
    }

    ## Return the unit quantity for an item ID on a trade side, or 0 when absent.
    units_for_item : List(Line), Str -> U64
    units_for_item = |lines, item_id| match find_line(lines, item_id) {
        Ok(line) => line.units
        Err(_) => 0
    }

    ## Return Bool.True iff the item appears on either side of the trade offer.
    has_item : Offer, Str -> Bool
    has_item = |offer, item_id|
        List.any(offer.give, |line| line.item == item_id) or List.any(offer.receive, |line| line.item == item_id)

    ## Compare two offers for identical trade ID, revision, and unordered line terms.
    same_terms : Offer, Offer -> Bool
    same_terms = |left, right|
        left.trade_id == right.trade_id
            and left.revision == right.revision
            and same_side(left.give, right.give)
            and same_side(left.receive, right.receive)
}

units_for : List(TradeReview.Line), Str -> U64
units_for = |lines, item_id| List.fold_until(lines, 0.U64, |_, line|
    if line.item == item_id { Break(line.units) } else { Continue(0.U64) })

side_difference : List(TradeReview.Line), List(TradeReview.Line) -> List(TradeReview.Change)
side_difference = |before, after| {
    changed = List.fold(before, [], |result, old_line| {
        amount = units_for(after, old_line.item)
        if amount == old_line.units { result }
        else { List.append(result, { item: old_line.item, previous: old_line.units, current: amount }) }
    })
    List.fold(after, changed, |result, new_line| if units_for(before, new_line.item) != 0 { result }
        else { List.append(result, { item: new_line.item, previous: 0, current: new_line.units }) })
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

expect {
    offer = {
        trade_id: "trade-99",
        revision: 1,
        give: [{ item: "ore", units: 4 }, { item: "wood", units: 2 }],
        receive: [{ item: "gem", units: 1 }],
    }
    reordered = {
        ..offer,
        give: [{ item: "wood", units: 2 }, { item: "ore", units: 4 }],
    }
    revised = {
        trade_id: "trade-99",
        revision: 2,
        give: [{ item: "ore", units: 5 }, { item: "clay", units: 3 }],
        receive: [{ item: "gem", units: 1 }],
    }
    reviewed = TradeReview.review(offer) ?? crash "valid offer"
    same_diff = TradeReview.difference(reviewed, reordered) ?? crash "same diff"
    changed_diff = TradeReview.difference(reviewed, revised) ?? crash "changed diff"
    added_change = { item: "clay", previous: 0, current: 3 }
    removed_change = { item: "wood", previous: 2, current: 0 }
    modified_change = { item: "ore", previous: 4, current: 5 }
    TradeReview.is_unchanged(same_diff)
        and TradeReview.change_count(same_diff) == 0
        and !TradeReview.has_side_changes(same_diff)
        and !TradeReview.is_unchanged(changed_diff)
        and TradeReview.change_count(changed_diff) == 3
        and TradeReview.has_side_changes(changed_diff)
        and TradeReview.is_added(added_change)
        and !TradeReview.is_removed(added_change)
        and TradeReview.is_removed(removed_change)
        and !TradeReview.is_added(removed_change)
        and !TradeReview.is_added(modified_change)
        and !TradeReview.is_removed(modified_change)
}

expect {
    offer = {
        trade_id: "trade-99",
        revision: 1,
        give: [{ item: "ore", units: 4 }, { item: "wood", units: 2 }],
        receive: [{ item: "gem", units: 1 }],
    }
    reordered = { ..offer, give: [{ item: "wood", units: 2 }, { item: "ore", units: 4 }] }
    changed_qty = { ..offer, receive: [{ item: "gem", units: 2 }] }
    bad_trade = { ..offer, trade_id: "   " }
    zero_units = { ..offer, give: [{ item: "ore", units: 0 }] }
    over_units = { ..offer, give: [{ item: "ore", units: 1000 }] }
    TradeReview.units_for_item(offer.give, "ore") == 4
        and TradeReview.units_for_item(offer.give, "missing") == 0
        and TradeReview.has_item(offer, "gem")
        and !TradeReview.has_item(offer, "coal")
        and TradeReview.same_terms(offer, reordered)
        and !TradeReview.same_terms(offer, changed_qty)
        and match TradeReview.find_line(offer.give, "wood") {
            Ok(line) => line.units == 2
            Err(_) => Bool.False
        }
        and match TradeReview.find_line(offer.give, "gem") {
            Err(NotFound) => Bool.True
            _ => Bool.False
        }
        and match (TradeReview.review(bad_trade), TradeReview.review(zero_units), TradeReview.review(over_units)) {
            (Err(TradeReview.Failure.BadTradeId), Err(TradeReview.Failure.BadLine), Err(TradeReview.Failure.BadLine)) => Bool.True
            _ => Bool.False
        }
}

expect {
    offer = {
        trade_id: "trade-99",
        revision: 1,
        give: [{ item: "ore", units: 4 }, { item: "wood", units: 2 }],
        receive: [{ item: "gem", units: 1 }],
    }
    reordered = {
        ..offer,
        give: [{ item: "wood", units: 2 }, { item: "ore", units: 4 }],
    }
    revised = {
        trade_id: "trade-99",
        revision: 2,
        give: [{ item: "ore", units: 5 }, { item: "clay", units: 3 }],
        receive: [{ item: "gem", units: 1 }],
    }
    reviewed = TradeReview.review(offer) ?? crash "valid offer"
    same_diff = TradeReview.difference(reviewed, reordered) ?? crash "same diff"
    changed_diff = TradeReview.difference(reviewed, revised) ?? crash "changed diff"
    added_change = { item: "clay", previous: 0, current: 3 }
    removed_change = { item: "wood", previous: 2, current: 0 }
    modified_change = { item: "ore", previous: 4, current: 5 }
    TradeReview.is_unchanged(same_diff)
        and TradeReview.change_count(same_diff) == 0
        and !TradeReview.has_side_changes(same_diff)
        and !TradeReview.is_unchanged(changed_diff)
        and TradeReview.change_count(changed_diff) == 3
        and TradeReview.has_side_changes(changed_diff)
        and TradeReview.is_added(added_change)
        and !TradeReview.is_removed(added_change)
        and TradeReview.is_removed(removed_change)
        and !TradeReview.is_added(removed_change)
        and !TradeReview.is_added(modified_change)
        and !TradeReview.is_removed(modified_change)
}
