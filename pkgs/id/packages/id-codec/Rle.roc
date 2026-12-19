## Pure byte run-length encoding for repetitive tiles and fixture data.
Rle := {}.{
    Run := { value : U8, count : U64 }.{}
    Failure := [OverByteBudget, EmptyRun].{}

    ## Coalesce adjacent equal bytes. The caller's budget and the 65,536-byte
    ## SDK cap are checked before converting input.
    encode : List(U8), U64 -> Try(List(Run), Failure)
    encode = |bytes, max_bytes| {
        if List.len(bytes) > budget(max_bytes) { Err(OverByteBudget) }
        else { match List.first(bytes) {
            Err(_) => Ok([])
            Ok(first) => {
                state = List.fold(List.drop_first(bytes, 1), { out: [], run: { value: first, count: 1 } }, |acc, value|
                    if value == acc.run.value {
                        { ..acc, run: { ..acc.run, count: acc.run.count + 1 } }
                    } else {
                        { out: List.append(acc.out, acc.run), run: { value, count: 1 } }
                    }
                )
                Ok(List.append(state.out, state.run))
            }
        } }
    }

    ## Validate all run lengths before allocating output. Adjacent equal runs
    ## are accepted; a zero-length run is not a valid encoded value.
    decode : List(Run), U64 -> Try(List(U8), Failure)
    decode = |runs, max_bytes| {
        cap = budget(max_bytes)
        if List.len(runs) > cap { Err(OverByteBudget) }
        else {
            remaining = List.fold_until(runs, Ok(cap), |progress, run| match progress {
                Err(reason) => Break(Err(reason))
                Ok(left) =>
                    if run.count == 0 { Break(Err(EmptyRun)) }
                    else if run.count > left { Break(Err(OverByteBudget)) }
                    else { Continue(Ok(left - run.count)) }
            })
            match remaining {
                Err(reason) => Err(reason)
                Ok(left) => Ok(List.fold(runs, List.with_capacity(cap - left), |bytes, run|
                    List.concat(bytes, List.repeat(run.value, run.count))
                ))
            }
        }
    }

    budget : U64, U64 -> U64
    budget = |requested| if requested < 65536 { requested } else { 65536 }
}
