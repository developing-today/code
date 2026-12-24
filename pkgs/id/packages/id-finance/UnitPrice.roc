import foundation.Ratio

## Compare prices only after choosing one currency and one quantity unit.
UnitPrice := {}.{
    Offer := { cost_minor : U64, quantity : U64 }.{}

    ## Compare left price per unit with right, without rounding or a
    ## cross product. A zero quantity does not have a unit price.
    compare : Offer, Offer -> Try([Less, Equal, Greater], [ZeroQuantity])
    compare = |left, right| match Ratio.compare(left.cost_minor, left.quantity, right.cost_minor, right.quantity) {
        Err(ZeroDenominator) => Err(ZeroQuantity)
        Ok(order) => Ok(order)
    }

    ## Give the exact price per unit in minor currency units as a fraction.
    fraction : Offer -> Try(Ratio.Fraction, [ZeroQuantity])
    fraction = |offer| match Ratio.reduce(offer.cost_minor, offer.quantity) {
        Err(ZeroDenominator) => Err(ZeroQuantity)
        Ok(price) => Ok(price)
    }

    Purchase := { packs : U64, units : U64, cost_minor : U64 }.{}
    PurchaseFailure := [ZeroQuantity, Overflow].{}

    ## Round up to whole packages for one offer. No mixed offers or
    ## additional fees are modeled. Refuse either unrepresentable total.
    whole_pack_cost : Offer, U64 -> Try(Purchase, PurchaseFailure)
    whole_pack_cost = |offer, required| {
        if offer.quantity == 0 { Err(PurchaseFailure.ZeroQuantity) }
        else if required == 0 { Ok({ packs: 0, units: 0, cost_minor: 0 }) }
        else {
            packs = required / offer.quantity + (if required % offer.quantity == 0 { 0 } else { 1 })
            maximum = 18_446_744_073_709_551_615.U64
            if offer.quantity > maximum / packs or offer.cost_minor > maximum / packs {
                Err(PurchaseFailure.Overflow)
            } else { Ok({ packs, units: offer.quantity * packs, cost_minor: offer.cost_minor * packs }) }
        }
    }

    ## Buy at most the supplied pack cap without exceeding the budget.
    ## The cap also makes a free offer finite. Refuse unrepresentable units.
    affordable_whole_packs : Offer, U64, U64 -> Try(Purchase, PurchaseFailure)
    affordable_whole_packs = |offer, budget, pack_cap| {
        if offer.quantity == 0 { Err(PurchaseFailure.ZeroQuantity) }
        else {
            packs = if offer.cost_minor == 0 { pack_cap }
                else {
                    funded = budget / offer.cost_minor
                    if funded < pack_cap { funded } else { pack_cap }
                }
            maximum = 18_446_744_073_709_551_615.U64
            if packs > maximum / offer.quantity { Err(PurchaseFailure.Overflow) }
            else { Ok({ packs, units: packs * offer.quantity, cost_minor: packs * offer.cost_minor }) }
        }
    }

    WholePackPick := { offer : Offer, index : U64, total : Purchase }.{}
    WholePackFailure := [EmptyOffers, InvalidOffer(U64, PurchaseFailure)].{}

    ## Compare the total required to fulfill demand using one offer at a
    ## time. Keep the first equal-cost offer and reject malformed or
    ## unrepresentable proposals rather than skipping them.
    cheapest_whole_pack : List(Offer), U64 -> Try(WholePackPick, WholePackFailure)
    cheapest_whole_pack = |offers, required| {
        start : Try(WholePackPick, WholePackFailure)
        start = Err(WholePackFailure.EmptyOffers)
        List.fold_with_index(offers, start, |previous, candidate, index| match previous {
            Err(WholePackFailure.InvalidOffer(_, _)) => previous
            Err(WholePackFailure.EmptyOffers) => match whole_pack_cost(candidate, required) {
                Err(reason) => Err(WholePackFailure.InvalidOffer(index, reason))
                Ok(total) => Ok({ offer: candidate, index, total })
            }
            Ok(best) => match whole_pack_cost(candidate, required) {
                Err(reason) => Err(WholePackFailure.InvalidOffer(index, reason))
                Ok(total) => if total.cost_minor < best.total.cost_minor { Ok({ offer: candidate, index, total }) }
                    else { Ok(best) }
            }
        })
    }

    ## Return True when a valid offer has zero cost.
    is_free : Offer -> Try(Bool, [ZeroQuantity])
    is_free = |offer|
        if offer.quantity == 0 { Err(ZeroQuantity) }
        else { Ok(offer.cost_minor == 0) }

    ## Return the offer with the lower unit price, keeping left on ties.
    better : Offer, Offer -> Try(Offer, [ZeroQuantity])
    better = |left, right| match compare_offers(left, right) {
        Err(ZeroQuantity) => Err(ZeroQuantity)
        Ok(Greater) => Ok(right)
        Ok(Less) => Ok(left)
        Ok(Equal) => Ok(left)
    }

    Pick := { offer : Offer, index : U64 }.{}

    ## Return the first lowest-priced offer and its zero-based input index.
    ## Invalid quantities refuse the full list, even after finding a winner.
    cheapest_indexed : List(Offer) -> Try(Pick, [EmptyOffers, ZeroQuantity])
    cheapest_indexed = |offers| List.fold_with_index(offers, Err(EmptyOffers), |acc, candidate, index| match acc {
        Err(ZeroQuantity) => Err(ZeroQuantity)
        Err(EmptyOffers) =>
            if candidate.quantity == 0 { Err(ZeroQuantity) }
            else { Ok({ offer: candidate, index }) }
        Ok(best) => match compare_offers(best.offer, candidate) {
            Err(ZeroQuantity) => Err(ZeroQuantity)
            Ok(Greater) => Ok({ offer: candidate, index })
            Ok(Less) => Ok(best)
            Ok(Equal) => Ok(best)
        }
    })

    ## Return the first offer with the lowest unit price in a non-empty list.
    cheapest : List(Offer) -> Try(Offer, [EmptyOffers, ZeroQuantity])
    cheapest = |offers| match cheapest_indexed(offers) {
        Ok(pick) => Ok(pick.offer)
        Err(reason) => Err(reason)
    }

    ## Return True when an offer has a positive quantity.
    is_valid : Offer -> Bool
    is_valid = |offer| offer.quantity > 0

    ## Return the first highest-priced offer and its zero-based input index.
    ## Invalid quantities refuse the full list, even after finding a winner.
    priciest_indexed : List(Offer) -> Try(Pick, [EmptyOffers, ZeroQuantity])
    priciest_indexed = |offers| List.fold_with_index(offers, Err(EmptyOffers), |acc, candidate, index| match acc {
        Err(ZeroQuantity) => Err(ZeroQuantity)
        Err(EmptyOffers) =>
            if candidate.quantity == 0 { Err(ZeroQuantity) }
            else { Ok({ offer: candidate, index }) }
        Ok(best) => match compare_offers(best.offer, candidate) {
            Err(ZeroQuantity) => Err(ZeroQuantity)
            Ok(Less) => Ok({ offer: candidate, index })
            Ok(Greater) => Ok(best)
            Ok(Equal) => Ok(best)
        }
    })

    ## Return the first offer with the highest unit price in a non-empty list.
    priciest : List(Offer) -> Try(Offer, [EmptyOffers, ZeroQuantity])
    priciest = |offers| match priciest_indexed(offers) {
        Ok(pick) => Ok(pick.offer)
        Err(reason) => Err(reason)
    }

    ## Return the extra units bought when rounding up to whole packages for
    ## one offer. Returns 0 when required is 0 or an exact multiple of pack size.
    surplus_units : Offer, U64 -> Try(U64, PurchaseFailure)
    surplus_units = |offer, required| match whole_pack_cost(offer, required) {
        Ok(purchase) => Ok(purchase.units - required)
        Err(reason) => Err(reason)
    }
}

compare_offers : UnitPrice.Offer, UnitPrice.Offer -> Try([Less, Equal, Greater], [ZeroQuantity])
compare_offers = |left, right| match Ratio.compare(left.cost_minor, left.quantity, right.cost_minor, right.quantity) {
    Err(ZeroDenominator) => Err(ZeroQuantity)
    Ok(order) => Ok(order)
}
