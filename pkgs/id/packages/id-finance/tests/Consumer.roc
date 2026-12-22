import finance.UnitPrice

Consumer := {}.{}

offer : U64, U64 -> UnitPrice.Offer
offer = |cost_minor, quantity| { cost_minor, quantity }

expect match (
    UnitPrice.compare(offer(299, 3), offer(399, 4)),
    UnitPrice.compare(offer(399, 4), offer(299, 3)),
    UnitPrice.compare(offer(600, 4), offer(450, 3)),
    UnitPrice.fraction(offer(399, 6)),
) {
    (Ok(Less), Ok(Greater), Ok(Equal), Ok(exact)) => exact.numerator == 133 and exact.denominator == 2
    _ => Bool.False
}

expect match (
    UnitPrice.compare(offer(18446744073709551615, 18446744073709551614), offer(18446744073709551614, 18446744073709551613)),
    UnitPrice.compare(offer(400, 0), offer(300, 2)),
    UnitPrice.compare(offer(400, 2), offer(300, 0)),
    UnitPrice.fraction(offer(0, 0)),
    UnitPrice.fraction(offer(0, 99)),
) {
    (Ok(Less), Err(ZeroQuantity), Err(ZeroQuantity), Err(ZeroQuantity), Ok(free)) =>
        free.numerator == 0 and free.denominator == 1
    _ => Bool.False
}

expect {
    options = [offer(0, 1), offer(1, 3), offer(4, 3), offer(300, 3), offer(299, 3), offer(199, 2), offer(149, 1)]
    List.all(options, |a| List.all(options, |b| {
        left = a.cost_minor * b.quantity
        right = b.cost_minor * a.quantity
        match UnitPrice.compare(a, b) {
            Ok(Less) => left < right
            Ok(Equal) => left == right
            Ok(Greater) => left > right
            Err(_) => Bool.False
        }
    }))
}

expect match (
    UnitPrice.better(offer(299, 3), offer(399, 4)),
    UnitPrice.better(offer(399, 4), offer(299, 3)),
    UnitPrice.better(offer(600, 4), offer(450, 3)),
    UnitPrice.better(offer(300, 0), offer(100, 1)),
    UnitPrice.is_free(offer(0, 5)),
    UnitPrice.is_free(offer(1, 5)),
    UnitPrice.is_free(offer(0, 0)),
) {
    (Ok(a), Ok(b), Ok(tie), Err(ZeroQuantity), Ok(free_yes), Ok(free_no), Err(ZeroQuantity)) =>
        a.cost_minor == 299 and a.quantity == 3
            and b.cost_minor == 299 and b.quantity == 3
            and tie.cost_minor == 600 and tie.quantity == 4
            and free_yes and !free_no
    _ => Bool.False
}

expect match (
    UnitPrice.cheapest([]),
    UnitPrice.cheapest([offer(399, 4), offer(299, 3), offer(199, 2)]),
    UnitPrice.cheapest([offer(600, 4), offer(450, 3)]),
    UnitPrice.cheapest([offer(299, 3), offer(100, 0)]),
) {
    (Err(EmptyOffers), Ok(best), Ok(tie), Err(ZeroQuantity)) =>
        best.cost_minor == 199 and best.quantity == 2
            and tie.cost_minor == 600 and tie.quantity == 4
    _ => Bool.False
}

expect match (
    UnitPrice.cheapest_indexed([offer(400, 4), offer(199, 2), offer(398, 4), offer(501, 5)]),
    UnitPrice.cheapest_indexed([offer(0, 3), offer(1, 5), offer(0, 7)]),
    UnitPrice.cheapest_indexed([offer(0, 3), offer(1, 0)]),
    UnitPrice.cheapest_indexed([]),
) {
    (Ok(tied_choice), Ok(free_choice), Err(ZeroQuantity), Err(EmptyOffers)) =>
        tied_choice.index == 1 and tied_choice.offer.cost_minor == 199 and tied_choice.offer.quantity == 2
        and free_choice.index == 0 and free_choice.offer.quantity == 3
    _ => Bool.False
}
