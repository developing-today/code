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

    ## Validate all runs and return the exact decoded byte count without allocating.
    decoded_len : List(Run), U64 -> Try(U64, Failure)
    decoded_len = |runs, max_bytes| {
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
                Ok(left) => Ok(cap - left)
            }
        }
    }

    ## True when the run list is valid and decodes within the byte budget.
    is_valid_runs : List(Run), U64 -> Bool
    is_valid_runs = |runs, max_bytes| match decoded_len(runs, max_bytes) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Number of runs in the encoded list.
    run_count : List(Run) -> U64
    run_count = |runs| List.len(runs)

    ## True when every run is non-empty and no two adjacent runs share the same byte value.
    is_canonical : List(Run) -> Bool
    is_canonical = |runs| {
        state = List.fold_until(runs, { ok: Bool.True, prev: None }, |acc, run|
            if run.count == 0 {
                Break({ ..acc, ok: Bool.False })
            } else {
                match acc.prev {
                    Some(last) => if last == run.value {
                        Break({ ..acc, ok: Bool.False })
                    } else {
                        Continue({ ok: Bool.True, prev: Some(run.value) })
                    }
                    None => Continue({ ok: Bool.True, prev: Some(run.value) })
                }
            }
        )
        state.ok
    }

    budget : U64 -> U64
    budget = |requested| if requested < 65536 { requested } else { 65536 }
}

expect Rle.decoded_len([{ value: 1, count: 3 }, { value: 2, count: 2 }], 16) == Ok(5)
expect Rle.decoded_len([{ value: 1, count: 0 }], 16) == Err(EmptyRun)
expect Rle.decoded_len([{ value: 1, count: 10 }], 8) == Err(OverByteBudget)
expect Rle.is_valid_runs([{ value: 7, count: 4 }], 10) == Bool.True
expect Rle.is_valid_runs([{ value: 7, count: 0 }], 10) == Bool.False
expect Rle.run_count([{ value: 1, count: 2 }, { value: 3, count: 4 }]) == 2
expect Rle.is_canonical([{ value: 1, count: 2 }, { value: 2, count: 3 }]) == Bool.True
expect Rle.is_canonical([{ value: 1, count: 2 }, { value: 1, count: 3 }]) == Bool.False
expect Rle.is_canonical([{ value: 1, count: 0 }]) == Bool.False
