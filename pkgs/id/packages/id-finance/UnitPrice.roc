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

    ## Return the first offer with the lowest unit price in a non-empty list.
    cheapest : List(Offer) -> Try(Offer, [EmptyOffers, ZeroQuantity])
    cheapest = |offers| List.fold(offers, Err(EmptyOffers), |acc, candidate| match acc {
        Err(ZeroQuantity) => Err(ZeroQuantity)
        Err(EmptyOffers) =>
            if candidate.quantity == 0 { Err(ZeroQuantity) }
            else { Ok(candidate) }
        Ok(best) => match compare_offers(best, candidate) {
            Err(ZeroQuantity) => Err(ZeroQuantity)
            Ok(Greater) => Ok(candidate)
            Ok(Less) => Ok(best)
            Ok(Equal) => Ok(best)
        }
    })
}

compare_offers : UnitPrice.Offer, UnitPrice.Offer -> Try([Less, Equal, Greater], [ZeroQuantity])
compare_offers = |left, right| match Ratio.compare(left.cost_minor, left.quantity, right.cost_minor, right.quantity) {
    Err(ZeroDenominator) => Err(ZeroQuantity)
    Ok(order) => Ok(order)
}
