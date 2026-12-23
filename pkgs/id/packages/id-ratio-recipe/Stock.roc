## Plan complete crafting batches without exceeding available stock.
Stock := {}.{
    Ingredient := { per_batch : U64, available : U64 }.{}
    Plan := { batches : U64, remaining : List(U64) }.{}
    Failure := [TooManyParts, NoRequirement].{}

    ShortageFailure := [TooManyParts, NoRequirement, Overflow].{}

    ## Additional quantities needed for exactly the requested batch count.
    ## Zero means the corresponding ingredient is optional or already covered.
    shortages : List(Ingredient), U64 -> Try(List(U64), ShortageFailure)
    shortages = |ingredients, batches| {
        if List.len(ingredients) > 64 { Err(ShortageFailure.TooManyParts) }
        else if !List.any(ingredients, |part| part.per_batch > 0) { Err(ShortageFailure.NoRequirement) }
        else if List.any(ingredients, |part| part.per_batch > 0 and batches > 18446744073709551615.U64 / part.per_batch) {
            Err(ShortageFailure.Overflow)
        } else {
            Ok(List.map(ingredients, |part| {
                required = part.per_batch * batches
                if required > part.available { required - part.available } else { 0 }
            }))
        }
    }

    ## Zero-requirement ingredients are optional and retain their stock.
    ## Inputs and remaining stock use the same ingredient order.
    fit : List(Ingredient) -> Try(Plan, Failure)
    fit = |ingredients| {
        if List.len(ingredients) > 64 { Err(Failure.TooManyParts) }
        else if !List.any(ingredients, |part| part.per_batch > 0) { Err(Failure.NoRequirement) }
        else {
            batches = List.fold(ingredients, 18446744073709551615.U64, |limit, part| {
                if part.per_batch == 0 { limit }
                else {
                    supported = part.available / part.per_batch
                    if supported < limit { supported } else { limit }
                }
            })
            # Every product is at most the corresponding available stock.
            plan : Plan
            plan = { batches, remaining: List.map(ingredients, |part| part.available - part.per_batch * batches) }
            Ok(plan)
        }
    }

    ExplainedPlan := { plan : Plan, limiting_indices : List(U64) }.{}

    ## All required ingredients at the minimum whole-batch capacity.
    ## Include zero-capacity ties; keep original order and skip optional parts.
    fit_with_limits : List(Ingredient) -> Try(ExplainedPlan, Failure)
    fit_with_limits = |ingredients| match fit(ingredients) {
        Err(reason) => Err(reason)
        Ok(plan) => {
            limiting_indices = List.fold_with_index(ingredients, [], |prior, part, index|
                if part.per_batch > 0 and part.available / part.per_batch == plan.batches {
                    List.append(prior, index)
                } else { prior })
            Ok({ plan, limiting_indices })
        }
    }

    ConsumeFailure := [TooManyParts, NoRequirement, InsufficientStock].{}

    ## Stock remaining after exactly the requested count, or no result if
    ## any ingredient cannot cover it. Zero requested batches leave stock intact.
    consume : List(Ingredient), U64 -> Try(List(U64), ConsumeFailure)
    consume = |ingredients, batches| {
        if List.len(ingredients) > 64 { Err(ConsumeFailure.TooManyParts) }
        else if !List.any(ingredients, |part| part.per_batch > 0) { Err(ConsumeFailure.NoRequirement) }
        else if List.any(ingredients, |part| part.per_batch > 0 and batches > part.available / part.per_batch) {
            Err(ConsumeFailure.InsufficientStock)
        } else {
            # The capacity check guarantees every product fits in available.
            Ok(List.map(ingredients, |part| part.available - part.per_batch * batches))
        }
    }

    ReservedIngredient := { per_batch : U64, available : U64, reserved : U64 }.{}
    ReserveFailure := [TooManyParts, NoRequirement, ReserveExceedsStock].{}

    ## Plan only from stock above each reserve; remaining includes the reserve.
    fit_reserving : List(ReservedIngredient) -> Try(Plan, ReserveFailure)
    fit_reserving = |ingredients| {
        if List.len(ingredients) > 64 { Err(ReserveFailure.TooManyParts) }
        else if List.any(ingredients, |part| part.reserved > part.available) { Err(ReserveFailure.ReserveExceedsStock) }
        else {
            spendable = List.map(ingredients, |part| { per_batch: part.per_batch, available: part.available - part.reserved })
            match fit(spendable) {
                Err(Failure.TooManyParts) => Err(ReserveFailure.TooManyParts)
                Err(Failure.NoRequirement) => Err(ReserveFailure.NoRequirement)
                Ok(plan) => {
                    # A fit against spendable stock always leaves at least the reserve.
                    remaining = List.map(ingredients, |part| part.available - part.per_batch * plan.batches)
                    Ok({ batches: plan.batches, remaining })
                }
            }
        }
    }

    ## Explain the first unavailable batch while respecting protected stock.
    ## Indices still use the original ingredient order and omit optional parts.
    fit_reserving_with_limits : List(ReservedIngredient) -> Try(ExplainedPlan, ReserveFailure)
    fit_reserving_with_limits = |ingredients| match fit_reserving(ingredients) {
        Err(reason) => Err(reason)
        Ok(plan) => {
            limiting_indices = List.fold_with_index(ingredients, [], |prior, part, index|
                if part.per_batch > 0 and (part.available - part.reserved) / part.per_batch == plan.batches {
                    List.append(prior, index)
                } else { prior })
            Ok({ plan, limiting_indices })
        }
    }

    ReservedConsumeFailure := [TooManyParts, NoRequirement, ReserveExceedsStock, InsufficientStock].{}

    ## Spend exactly the requested batch count while preserving every reserve.
    consume_reserving : List(ReservedIngredient), U64 -> Try(List(U64), ReservedConsumeFailure)
    consume_reserving = |ingredients, batches| match fit_reserving(ingredients) {
        Err(ReserveFailure.TooManyParts) => Err(ReservedConsumeFailure.TooManyParts)
        Err(ReserveFailure.NoRequirement) => Err(ReservedConsumeFailure.NoRequirement)
        Err(ReserveFailure.ReserveExceedsStock) => Err(ReservedConsumeFailure.ReserveExceedsStock)
        Ok(plan) => if batches > plan.batches { Err(ReservedConsumeFailure.InsufficientStock) }
            else {
                # The fit guarantees each product is no more than spendable stock.
                Ok(List.map(ingredients, |part| part.available - part.per_batch * batches))
            }
    }

    ## Additional stock needed for the requested batches and reserves.
    ## An underfunded reserve is reported as a shortfall, even at zero batches.
    shortages_reserving : List(ReservedIngredient), U64 -> Try(List(U64), ShortageFailure)
    shortages_reserving = |ingredients, batches| {
        if List.len(ingredients) > 64 { Err(ShortageFailure.TooManyParts) }
        else if !List.any(ingredients, |part| part.per_batch > 0) { Err(ShortageFailure.NoRequirement) }
        else if List.any(ingredients, |part| part.per_batch > 0
            and batches > (18446744073709551615.U64 - part.reserved) / part.per_batch) {
            Err(ShortageFailure.Overflow)
        } else {
            Ok(List.map(ingredients, |part| {
                required = part.reserved + part.per_batch * batches
                if required > part.available { required - part.available } else { 0 }
            }))
        }
    }
}
