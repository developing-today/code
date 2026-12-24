import ratios.Batch
import ratios.Stock

Consumer := {}.{}

expect match (
    Batch.allocate([1, 1, 1], 2),
    Batch.allocate([1, 1, 5], 5),
    Batch.allocate([0, 2, 1, 0], 5),
    Batch.allocate([1, 0], 0),
) {
    (Ok([1, 1, 0]), Ok([1, 1, 3]), Ok([0, 3, 2, 0]), Ok([0, 0])) => Bool.True
    _ => Bool.False
}

expect match (
    Batch.allocate([], 5),
    Batch.allocate([0, 0], 0),
    Batch.allocate(List.repeat(1, 65), 5),
    Batch.allocate([18446744073709551615, 1], 3),
    Batch.allocate([18446744073709551615], 2),
    Batch.allocate([1], 18446744073709551615),
) {
    (Err(Batch.Failure.NoPositiveWeight), Err(Batch.Failure.NoPositiveWeight),
        Err(Batch.Failure.TooManyParts), Err(Batch.Failure.Overflow),
        Err(Batch.Failure.Overflow), Ok([18446744073709551615])) => Bool.True
    _ => Bool.False
}

expect {
    vectors = [[1, 3, 5], [0, 9, 1], [12, 18, 0, 3], [1, 1, 1], List.repeat(1, 64)]
    counts = List.map_with_index(List.repeat(0.U64, 65), |_, i| i)
    List.all(vectors, |weights| {
        sum = List.fold(weights, 0, |a, b| a + b)
        List.all(counts, |units| match Batch.allocate(weights, units) {
            Err(_) => Bool.False
            Ok(out) =>
                List.len(out) == List.len(weights) and List.fold(out, 0, |a, b| a + b) == units
                and List.all(List.map_with_index(out, |whole, index| {
                    weight = List.get(weights, index) ?? 0
                    floor = weight * units / sum
                    whole == floor or (weight != 0 and whole == floor + 1)
                }), |holds| holds)
        })
    })
}

expect {
    largest : U64
    largest = 18_446_744_073_709_551_615
    match (
        Batch.allocate([largest, largest, 0], 3),
        Batch.allocate_reduced([largest, largest, 0], 3),
        Batch.allocate_reduced([largest, 0, largest / 3], 8),
        Batch.allocate_reduced([largest, 1], 3),
    ) {
        (Err(Batch.Failure.Overflow), Ok([2, 1, 0]), Ok([6, 0, 2]), Err(Batch.Failure.Overflow)) => Bool.True
        _ => Bool.False
    }
}

expect {
    base : List(U64)
    base = [0, 2, 2, 3]
    units = List.map_with_index(List.repeat(0.U64, 40), |_, i| i)
    List.all([1.U64, 3, 70], |factor|
        List.all(units, |n| match (Batch.allocate(base, n), Batch.allocate_reduced(List.map(base, |w| w * factor), n)) {
            (Ok(expected), Ok(actual)) => actual == expected
            _ => Bool.False
        })
    )
}

expect match (Batch.allocate_reduced([], 9), Batch.allocate_reduced([0, 0], 0), Batch.allocate_reduced(List.repeat(0, 65), 0)) {
    (Err(Batch.Failure.NoPositiveWeight), Err(Batch.Failure.NoPositiveWeight), Err(Batch.Failure.TooManyParts)) => Bool.True
    _ => Bool.False
}

expect match Stock.fit([{ per_batch: 3, available: 7 }, { per_batch: 2, available: 5 }, { per_batch: 0, available: 9 }]) {
    Ok(plan) => plan.batches == 2 and plan.remaining == [1, 1, 9]
    Err(_) => Bool.False
}

expect match Stock.fit([{ per_batch: 1, available: 0 }, { per_batch: 3, available: 11 }]) {
    Ok(plan) => plan.batches == 0 and plan.remaining == [0, 11]
    Err(_) => Bool.False
}

expect {
    max : U64
    max = 18446744073709551615
    match (Stock.fit([{ per_batch: 1, available: max }]), Stock.fit([{ per_batch: max, available: max }])) {
        (Ok(many), Ok(one)) => many.batches == max and many.remaining == [0] and one.batches == 1 and one.remaining == [0]
        _ => Bool.False
    }
}

expect match (
    Stock.fit([]),
    Stock.fit([{ per_batch: 0, available: 7 }]),
    Stock.fit(List.repeat({ per_batch: 1, available: 5 }, 65)),
) {
    (Err(Stock.Failure.NoRequirement), Err(Stock.Failure.NoRequirement), Err(Stock.Failure.TooManyParts)) => Bool.True
    _ => Bool.False
}

expect {
    parts = List.repeat({ per_batch: 3, available: 10 }, 64)
    match Stock.fit(parts) {
        Ok(plan) => plan.batches == 3 and plan.remaining == List.repeat(1, 64)
        Err(_) => Bool.False
    }
}

expect {
    ingredients : List(Stock.Ingredient)
    ingredients = [{ per_batch: 3, available: 7 }, { per_batch: 2, available: 5 }, { per_batch: 0, available: 99 }]
    match (Stock.shortages(ingredients, 3), Stock.shortages(ingredients, 2), Stock.shortages(ingredients, 0)) {
        (Ok(three), Ok(two), Ok(zero)) => three == [2, 1, 0] and two == [0, 0, 0] and zero == [0, 0, 0]
        _ => Bool.False
    }
}

expect match (Stock.shortages([{ per_batch: 1, available: 0 }], 18446744073709551615),
    Stock.shortages([{ per_batch: 2, available: 18446744073709551615 }], 9223372036854775808),
    Stock.shortages(List.repeat({ per_batch: 1, available: 0 }, 65), 0),
    Stock.shortages([{ per_batch: 0, available: 1 }], 1)) {
    (Ok(full), Err(Stock.ShortageFailure.Overflow), Err(Stock.ShortageFailure.TooManyParts),
        Err(Stock.ShortageFailure.NoRequirement)) => full == [18446744073709551615]
    _ => Bool.False
}

expect {
    ingredients = [{ per_batch: 3, available: 7 }, { per_batch: 2, available: 5 }, { per_batch: 0, available: 9 }]
    match (Stock.consume(ingredients, 1), Stock.consume(ingredients, 2), Stock.consume(ingredients, 3),
        Stock.consume(ingredients, 0)) {
        (Ok([4, 3, 9]), Ok([1, 1, 9]), Err(Stock.ConsumeFailure.InsufficientStock), Ok([7, 5, 9])) => Bool.True
        _ => Bool.False
    }
}

expect match (
    Stock.consume([{ per_batch: 18446744073709551615, available: 18446744073709551615 }], 2),
    Stock.consume([{ per_batch: 18446744073709551615, available: 18446744073709551615 }], 1),
    Stock.consume([{ per_batch: 0, available: 1 }], 0),
) {
    (Err(Stock.ConsumeFailure.InsufficientStock), Ok([0]), Err(Stock.ConsumeFailure.NoRequirement)) => Bool.True
    _ => Bool.False
}

expect match (
    Stock.fit_reserving([{ per_batch: 3, available: 7, reserved: 2 }, { per_batch: 2, available: 5, reserved: 1 },
        { per_batch: 0, available: 9, reserved: 8 }]),
    Stock.fit_reserving([{ per_batch: 1, available: 3, reserved: 3 }]),
    Stock.fit_reserving([{ per_batch: 1, available: 18446744073709551615, reserved: 1 }]),
) {
    (Ok(one), Ok(none), Ok(large)) =>
        one.batches == 1 and one.remaining == [4, 3, 9]
        and none.batches == 0 and none.remaining == [3]
        and large.batches == 18446744073709551614 and large.remaining == [1]
    _ => Bool.False
}

expect match (
    Stock.fit_reserving([{ per_batch: 1, available: 3, reserved: 0 }, { per_batch: 0, available: 1, reserved: 2 }]),
    Stock.fit_reserving([{ per_batch: 0, available: 3, reserved: 3 }]),
) {
    (Err(Stock.ReserveFailure.ReserveExceedsStock), Err(Stock.ReserveFailure.NoRequirement)) => Bool.True
    _ => Bool.False
}

reserve_plan_is_maximal : U64, U64, U64, U64, U64, U64 -> Bool
reserve_plan_is_maximal = |available_a, available_b, reserve_a, reserve_b, per_a, per_b|
    match Stock.fit_reserving([
        { per_batch: per_a, available: available_a, reserved: reserve_a },
        { per_batch: per_b, available: available_b, reserved: reserve_b },
    ]) {
        Err(Stock.ReserveFailure.ReserveExceedsStock) => reserve_a > available_a or reserve_b > available_b
        Err(Stock.ReserveFailure.NoRequirement) =>
            per_a == 0 and per_b == 0 and reserve_a <= available_a and reserve_b <= available_b
        Err(_) => Bool.False
        Ok(plan) => if reserve_a > available_a or reserve_b > available_b or (per_a == 0 and per_b == 0) or plan.batches > 5 {
            Bool.False
        } else {
            next = plan.batches + 1
            maximal = per_a * next + reserve_a > available_a or per_b * next + reserve_b > available_b
            maximal and match Stock.consume([
                    { per_batch: per_a, available: available_a },
                    { per_batch: per_b, available: available_b },
                ], plan.batches) {
                    Ok([left_a, left_b]) => left_a >= reserve_a and left_b >= reserve_b and plan.remaining == [left_a, left_b]
                    _ => Bool.False
                }
        }
    }

expect {
    stock = [0.U64, 1, 2, 3, 4, 5]
    requirements = [0.U64, 1, 2, 3]
    List.all(stock, |a| List.all(stock, |b| List.all(stock, |reserve_a| List.all(stock, |reserve_b|
        List.all(requirements, |per_a| List.all(requirements, |per_b|
            reserve_plan_is_maximal(a, b, reserve_a, reserve_b, per_a, per_b)))))))
}

expect {
    stock = [{ per_batch: 3, available: 11, reserved: 2 }, { per_batch: 2, available: 8, reserved: 2 },
        { per_batch: 0, available: 5, reserved: 5 }]
    match (Stock.consume_reserving(stock, 0), Stock.consume_reserving(stock, 2),
        Stock.consume_reserving(stock, 3), Stock.consume_reserving(stock, 4)) {
        (Ok([11, 8, 5]), Ok([5, 4, 5]), Ok([2, 2, 5]), Err(Stock.ReservedConsumeFailure.InsufficientStock)) => Bool.True
        _ => Bool.False
    }
}

expect match (
    Stock.consume_reserving([{ per_batch: 1, available: 1, reserved: 2 }], 0),
    Stock.consume_reserving([{ per_batch: 0, available: 2, reserved: 2 }], 0),
    Stock.consume_reserving([{ per_batch: 18446744073709551615, available: 18446744073709551615, reserved: 1 }], 2),
) {
    (Err(Stock.ReservedConsumeFailure.ReserveExceedsStock), Err(Stock.ReservedConsumeFailure.NoRequirement),
        Err(Stock.ReservedConsumeFailure.InsufficientStock)) => Bool.True
    _ => Bool.False
}

expect {
    reserve_shopping_fixture = [
        { per_batch: 3, available: 5, reserved: 2 },
        { per_batch: 2, available: 9, reserved: 1 },
        { per_batch: 0, available: 2, reserved: 5 },
    ]
    match (Stock.shortages_reserving(reserve_shopping_fixture, 3),
        Stock.shortages_reserving(reserve_shopping_fixture, 0)) {
        (Ok([6, 0, 3]), Ok([0, 0, 3])) => Bool.True
        _ => Bool.False
    }
}

expect match (
    Stock.shortages_reserving([{ per_batch: 1, available: 0, reserved: 18446744073709551615 }], 1),
    Stock.shortages_reserving([{ per_batch: 1, available: 0, reserved: 18446744073709551614 }], 1),
    Stock.shortages_reserving([{ per_batch: 0, available: 0, reserved: 1 }], 1),
) {
    (Err(Stock.ShortageFailure.Overflow), Ok([18446744073709551615]), Err(Stock.ShortageFailure.NoRequirement)) => Bool.True
    _ => Bool.False
}

shortage_replenishment_matches : Stock.ReservedIngredient, Stock.ReservedIngredient, U64 -> Bool
shortage_replenishment_matches = |left_stock, right_stock, count_to_make|
    match Stock.shortages_reserving([left_stock, right_stock], count_to_make) {
        Err(Stock.ShortageFailure.NoRequirement) => left_stock.per_batch == 0 and right_stock.per_batch == 0
        Err(_) => Bool.False
        Ok([left_needed, right_needed]) => {
            left_use = left_stock.per_batch * count_to_make
            right_use = right_stock.per_batch * count_to_make
            match Stock.consume_reserving([
                { ..left_stock, available: left_stock.available + left_needed },
                { ..right_stock, available: right_stock.available + right_needed },
            ], count_to_make) {
                Ok([left_remains, right_remains]) =>
                    left_remains >= left_stock.reserved and right_remains >= right_stock.reserved
                    and (left_needed == 0 or left_remains == left_stock.reserved)
                    and (right_needed == 0 or right_remains == right_stock.reserved)
                    and left_remains + left_use == left_stock.available + left_needed
                    and right_remains + right_use == right_stock.available + right_needed
                _ => Bool.False
            }
        }
        _ => Bool.False
    }

expect {
    shortage_small = [0.U64, 1, 2, 3]
    shortage_cases = List.map_with_index(List.repeat(Bool.True, 64), |_, i|
        { available: i % 4, reserved: (i / 4) % 4, per_batch: i / 16 })
    List.all(shortage_cases, |left_stock| List.all(shortage_cases, |right_stock|
        List.all(shortage_small, |count_to_make| shortage_replenishment_matches(left_stock, right_stock, count_to_make))))
}

expect match (
    Stock.fit_with_limits([{ per_batch: 3, available: 7 }, { per_batch: 0, available: 0 }, { per_batch: 2, available: 5 }]),
    Stock.fit_with_limits([{ per_batch: 1, available: 0 }, { per_batch: 1, available: 9 }, { per_batch: 4, available: 3 }]),
    Stock.fit_with_limits([{ per_batch: 1, available: 18446744073709551615 }]),
    Stock.fit_with_limits([{ per_batch: 0, available: 0 }]),
    Stock.fit_with_limits(List.repeat({ per_batch: 1, available: 1 }, 65)),
) {
    (Ok(tied), Ok(unavailable), Ok(at_max), Err(Stock.Failure.NoRequirement), Err(Stock.Failure.TooManyParts)) =>
        tied.plan.batches == 2 and tied.plan.remaining == [1, 0, 1] and tied.limiting_indices == [0, 2]
        and unavailable.plan.batches == 0 and unavailable.limiting_indices == [0, 2]
        and at_max.plan.batches == 18446744073709551615 and at_max.limiting_indices == [0]
    _ => Bool.False
}

expect match (
    Stock.fit_reserving_with_limits([
        { per_batch: 3, available: 10, reserved: 5 },
        { per_batch: 0, available: 4, reserved: 4 },
        { per_batch: 2, available: 4, reserved: 2 },
        { per_batch: 1, available: 6, reserved: 0 },
    ]),
    Stock.fit_reserving_with_limits([{ per_batch: 3, available: 7, reserved: 7 }]),
    Stock.fit_reserving_with_limits([{ per_batch: 0, available: 1, reserved: 2 }]),
    Stock.fit_reserving_with_limits([{ per_batch: 0, available: 7, reserved: 7 }]),
) {
    (Ok(tied), Ok(fully_reserved), Err(Stock.ReserveFailure.ReserveExceedsStock), Err(Stock.ReserveFailure.NoRequirement)) =>
        tied.plan.batches == 1 and tied.plan.remaining == [7, 4, 2, 5] and tied.limiting_indices == [0, 2]
        and fully_reserved.plan.batches == 0 and fully_reserved.plan.remaining == [7]
        and fully_reserved.limiting_indices == [0]
    _ => Bool.False
}

expect {
    needs = [1.U64, 2, 3]
    stocks = [0.U64, 1, 2, 5, 8]
    reserves = [0.U64, 1, 2]
    trials = [0.U64, 1, 2, 3, 4, 5, 6, 7, 8]
    List.all(needs, |clay_need| List.all(needs, |fiber_need|
        List.all(stocks, |clay_stock| List.all(stocks, |fiber_stock|
            List.all(reserves, |clay_keep| List.all(reserves, |fiber_keep| {
                ingredients : List(Stock.ReservedIngredient)
                ingredients = [
                    { per_batch: clay_need, available: clay_stock, reserved: clay_keep },
                    { per_batch: 0, available: 2, reserved: 2 },
                    { per_batch: fiber_need, available: fiber_stock, reserved: fiber_keep },
                ]
                fit_result = Stock.fit_reserving_with_limits(ingredients)
                if clay_keep > clay_stock or fiber_keep > fiber_stock {
                    match fit_result {
                        Err(Stock.ReserveFailure.ReserveExceedsStock) => Bool.True
                        _ => Bool.False
                    }
                } else {
                    max_count = List.fold(trials, 0.U64, |best_count, attempt|
                        if attempt * clay_need + clay_keep <= clay_stock and attempt * fiber_need + fiber_keep <= fiber_stock {
                            attempt
                        } else { best_count })
                    clay_left = clay_stock - max_count * clay_need
                    fiber_left = fiber_stock - max_count * fiber_need
                    clay_indices = if clay_left < clay_keep + clay_need { [0.U64] } else { [] }
                    fiber_indices = if fiber_left < fiber_keep + fiber_need { [2.U64] } else { [] }
                    match fit_result {
                        Ok(explained) => explained.plan.batches == max_count
                            and explained.plan.remaining == [clay_left, 2, fiber_left]
                            and explained.limiting_indices == List.concat(clay_indices, fiber_indices)
                        _ => Bool.False
                    }
                }
            }))))))
}

# The maximum supported recipe length includes optional entries and keeps
# the first and last limiting indices stable in both reserve modes.
expect {
    line : List(Stock.ReservedIngredient)
    line = List.map_with_index(List.repeat(Bool.True, 64), |_, i|
        if i == 0 { { per_batch: 2, available: 7, reserved: 1 } }
        else if i == 63 { { per_batch: 3, available: 10, reserved: 1 } }
        else { { per_batch: 0, available: 5, reserved: 4 } })
    plain = List.map(line, |ingredient| { per_batch: ingredient.per_batch, available: ingredient.available })
    expected = List.concat([1.U64], List.concat(List.repeat(5.U64, 62), [1.U64]))
    match (Stock.fit_with_limits(plain), Stock.fit_reserving_with_limits(line), Stock.consume_reserving(line, 3)) {
        (Ok(normal), Ok(protected), Ok(after)) =>
            normal.plan.batches == 3 and protected.plan.batches == 3
                and normal.limiting_indices == [0, 63] and protected.limiting_indices == [0, 63]
                and normal.plan.remaining == expected and protected.plan.remaining == expected
                and after == expected
        _ => Bool.False
    }
}
