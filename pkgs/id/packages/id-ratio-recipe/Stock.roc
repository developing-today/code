## Plan complete crafting batches without exceeding available stock.
Stock := {}.{
    Ingredient := { per_batch : U64, available : U64 }.{}
    Plan := { batches : U64, remaining : List(U64) }.{}
    Failure := [TooManyParts, NoRequirement].{}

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
}
