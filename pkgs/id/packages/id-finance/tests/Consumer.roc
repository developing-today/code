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

expect match (
    UnitPrice.whole_pack_cost(offer(299, 3), 5),
    UnitPrice.whole_pack_cost(offer(399, 4), 4),
    UnitPrice.whole_pack_cost(offer(299, 3), 0),
    UnitPrice.whole_pack_cost(offer(0, 0), 0),
    UnitPrice.whole_pack_cost(offer(18446744073709551615, 1), 2),
    UnitPrice.whole_pack_cost(offer(0, 2), 18446744073709551615),
    UnitPrice.whole_pack_cost(offer(1, 1), 18446744073709551615),
) {
    (Ok(rounded), Ok(exact_pack), Ok(no_packs), Err(UnitPrice.PurchaseFailure.ZeroQuantity),
        Err(UnitPrice.PurchaseFailure.Overflow), Err(UnitPrice.PurchaseFailure.Overflow), Ok(limit_purchase)) =>
        rounded.packs == 2 and rounded.units == 6 and rounded.cost_minor == 598
        and exact_pack.packs == 1 and exact_pack.units == 4 and exact_pack.cost_minor == 399
        and no_packs.packs == 0 and no_packs.units == 0 and no_packs.cost_minor == 0
        and limit_purchase.packs == 18446744073709551615 and limit_purchase.cost_minor == 18446744073709551615
    _ => Bool.False
}

# Enumerate sufficient pack counts instead of reproducing the ceil formula.
expect {
    quantities = [1.U64, 2, 3, 4, 5, 7, 9]
    requirements = [0.U64, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    candidates = [0.U64, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    List.all(quantities, |size| List.all(requirements, |needed| {
        sufficient = List.keep_if(candidates, |count| count * size >= needed)
        match (List.first(sufficient), UnitPrice.whole_pack_cost(offer(17, size), needed)) {
            (Ok(minimum), Ok(result)) =>
                result.packs == minimum and result.units == minimum * size and result.cost_minor == minimum * 17
            _ => Bool.False
        }
    }))
}

expect match (
    UnitPrice.cheapest_whole_pack([offer(299, 3), offer(399, 4), offer(550, 5), offer(550, 6)], 5),
    UnitPrice.cheapest_whole_pack([offer(299, 3), offer(100, 4)], 0),
    UnitPrice.cheapest_whole_pack([], 4),
    UnitPrice.cheapest_whole_pack([offer(0, 1), offer(0, 0)], 4),
    UnitPrice.cheapest_whole_pack([offer(0, 1), offer(18446744073709551615, 1)], 4),
) {
    (Ok(best_pack), Ok(zero_demand), Err(UnitPrice.WholePackFailure.EmptyOffers),
        Err(UnitPrice.WholePackFailure.InvalidOffer(1, UnitPrice.PurchaseFailure.ZeroQuantity)),
        Err(UnitPrice.WholePackFailure.InvalidOffer(1, UnitPrice.PurchaseFailure.Overflow))) =>
        best_pack.index == 2 and best_pack.offer.quantity == 5 and best_pack.total.packs == 1
            and best_pack.total.units == 5 and best_pack.total.cost_minor == 550
            and zero_demand.index == 0 and zero_demand.total.packs == 0 and zero_demand.total.cost_minor == 0
    _ => Bool.False
}

expect match (
    UnitPrice.affordable_whole_packs(offer(299, 3), 600, 4),
    UnitPrice.affordable_whole_packs(offer(299, 3), 598, 1),
    UnitPrice.affordable_whole_packs(offer(299, 3), 298, 4),
    UnitPrice.affordable_whole_packs(offer(0, 2), 0, 7),
    UnitPrice.affordable_whole_packs(offer(0, 2), 0, 0),
    UnitPrice.affordable_whole_packs(offer(0, 0), 0, 0),
    UnitPrice.affordable_whole_packs(offer(0, 2), 0, 18446744073709551615),
    UnitPrice.affordable_whole_packs(offer(18446744073709551615, 1), 18446744073709551615, 6),
) {
    (Ok(rounded), Ok(capped), Ok(insufficient), Ok(free), Ok(no_stock),
        Err(UnitPrice.PurchaseFailure.ZeroQuantity), Err(UnitPrice.PurchaseFailure.Overflow), Ok(exact_max)) =>
        rounded.packs == 2 and rounded.units == 6 and rounded.cost_minor == 598
        and capped.packs == 1 and capped.cost_minor == 299
        and insufficient.packs == 0 and insufficient.units == 0 and insufficient.cost_minor == 0
        and free.packs == 7 and free.units == 14 and free.cost_minor == 0
        and no_stock.packs == 0 and exact_max.packs == 1 and exact_max.cost_minor == 18446744073709551615
    _ => Bool.False
}

expect {
    pack_candidates = [0.U64, 1, 2, 3, 4, 5, 6]
    List.all([1.U64, 2, 7], |size|
        List.all([0.U64, 1, 3, 5, 11], |fee|
            List.all([0.U64, 1, 2, 3, 4, 5, 6, 9, 10, 11, 12, 30, 66], |budget|
                List.all(pack_candidates, |cap| {
                    possible = List.keep_if(pack_candidates, |candidate| candidate <= cap and candidate * fee <= budget)
                    by_enumeration = List.fold(possible, 0.U64, |largest, candidate|
                        if candidate > largest { candidate } else { largest })
                    match UnitPrice.affordable_whole_packs(offer(fee, size), budget, cap) {
                        Ok(total) => total.packs == by_enumeration
                            and total.units == by_enumeration * size
                            and total.cost_minor == by_enumeration * fee
                        _ => Bool.False
                    }
                }))))
}

expect UnitPrice.is_valid(offer(0, 1)) and UnitPrice.is_valid(offer(299, 3)) and !UnitPrice.is_valid(offer(299, 0))

expect match (
    UnitPrice.priciest([]),
    UnitPrice.priciest([offer(199, 2), offer(299, 3), offer(399, 4)]),
    UnitPrice.priciest([offer(600, 4), offer(450, 3)]),
    UnitPrice.priciest([offer(299, 3), offer(100, 0)]),
) {
    (Err(EmptyOffers), Ok(highest), Ok(tie), Err(ZeroQuantity)) =>
        highest.cost_minor == 399 and highest.quantity == 4
            and tie.cost_minor == 600 and tie.quantity == 4
    _ => Bool.False
}

expect match (
    UnitPrice.priciest_indexed([offer(199, 2), offer(400, 4), offer(300, 3), offer(100, 2)]),
    UnitPrice.priciest_indexed([offer(0, 3), offer(1, 0)]),
    UnitPrice.priciest_indexed([]),
) {
    (Ok(tied_high), Err(ZeroQuantity), Err(EmptyOffers)) =>
        tied_high.index == 1 and tied_high.offer.cost_minor == 400 and tied_high.offer.quantity == 4
    _ => Bool.False
}

expect match (
    UnitPrice.surplus_units(offer(299, 3), 5),
    UnitPrice.surplus_units(offer(399, 4), 4),
    UnitPrice.surplus_units(offer(299, 3), 0),
    UnitPrice.surplus_units(offer(0, 0), 5),
    UnitPrice.surplus_units(offer(0, 2), 18446744073709551615),
) {
    (Ok(1), Ok(0), Ok(0), Err(UnitPrice.PurchaseFailure.ZeroQuantity), Err(UnitPrice.PurchaseFailure.Overflow)) => Bool.True
    _ => Bool.False
}
