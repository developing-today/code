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
}
