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

    ## Validate all run lengths and return the expanded byte count without
    ## allocating the decoded buffer.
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

    Summary := { expanded_bytes : U64, input_runs : U64, canonical_runs : U64 }.{}

    ## Inspect validated run counts without expanding or normalizing data.
    summarize : List(Run), U64 -> Try(Summary, Failure)
    summarize = |runs, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(expanded_bytes) => match List.first(runs) {
            Err(_) => Ok({ expanded_bytes, input_runs: 0, canonical_runs: 0 })
            Ok(first) => {
                counted = List.fold(List.drop_first(runs, 1), { value: first.value, count: 1.U64 }, |state, next|
                    if state.value == next.value { state }
                    else { value: next.value, count: state.count + 1 })
                Ok({ expanded_bytes, input_runs: List.len(runs), canonical_runs: counted.count })
            }
        }
    }

    ## Canonicalize repeated runs without constructing the expanded bytes.
    normalize : List(Run), U64 -> Try(List(Run), Failure)
    normalize = |runs, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => match List.first(runs) {
            Err(_) => Ok([])
            Ok(first) => {
                state = List.fold(List.drop_first(runs, 1), { out: [], run: first }, |prior, next|
                    if prior.run.value == next.value {
                        { ..prior, run: { ..prior.run, count: prior.run.count + next.count } }
                    } else { { out: List.append(prior.out, prior.run), run: next } }
                )
                Ok(List.append(state.out, state.run))
            }
        }
    }

    ## Validate all run lengths before allocating output. Adjacent equal runs
    ## are accepted; a zero-length run is not a valid encoded value.
    decode : List(Run), U64 -> Try(List(U8), Failure)
    decode = |runs, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(total) => Ok(List.fold(runs, List.with_capacity(total), |bytes, run|
            List.concat(bytes, List.repeat(run.value, run.count))
        ))
    }

    WindowFailure := [Malformed(Failure), Outside].{}

    ## Validate the full stream and expand only the exact byte window.
    decode_window : List(Run), U64, U64, U64 -> Try(List(U8), WindowFailure)
    decode_window = |runs, offset, length, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(WindowFailure.Malformed(reason))
        Ok(total) => if offset > total { Err(WindowFailure.Outside) }
            else if length > total - offset { Err(WindowFailure.Outside) }
            else if length == 0 { Ok([]) }
            else {
                stop = offset + length
                result = List.fold_until(runs, { at: 0.U64, bytes: List.with_capacity(length) }, |prior, run| {
                    end = prior.at + run.count
                    take_start = if prior.at > offset { prior.at } else { offset }
                    take_end = if end < stop { end } else { stop }
                    bytes = if take_end > take_start {
                        List.concat(prior.bytes, List.repeat(run.value, take_end - take_start))
                    } else { prior.bytes }
                    next = { at: end, bytes }
                    if end >= stop { Break(next) } else { Continue(next) }
                })
                Ok(result.bytes)
            }
    }

    ## Return a canonical run window without expanding bytes. Validate
    ## the entire source, including any suffix outside the window.
    slice_runs : List(Run), U64, U64, U64 -> Try(List(Run), WindowFailure)
    slice_runs = |runs, offset, length, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(WindowFailure.Malformed(reason))
        Ok(total) => if offset > total { Err(WindowFailure.Outside) }
            else if length > total - offset { Err(WindowFailure.Outside) }
            else if length == 0 { Ok([]) }
            else {
                stop = offset + length
                result = List.fold_until(runs, { at: 0.U64, clipped: [] }, |prior, run| {
                    end = prior.at + run.count
                    take_start = if prior.at > offset { prior.at } else { offset }
                    take_end = if end < stop { end } else { stop }
                    clipped = if take_end > take_start {
                        List.append(prior.clipped, { value: run.value, count: take_end - take_start })
                    } else { prior.clipped }
                    next = { at: end, clipped }
                    if end >= stop { Break(next) } else { Continue(next) }
                })
                match normalize(result.clipped, length) {
                    Ok(canonical) => Ok(canonical)
                    Err(reason) => Err(WindowFailure.Malformed(reason))
                }
            }
    }

    ## Read a single expanded byte without allocating an output list.
    ## A malformed suffix is still refused even for the first byte.
    byte_at : List(Run), U64, U64 -> Try(U8, WindowFailure)
    byte_at = |runs, offset, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(WindowFailure.Malformed(reason))
        Ok(total) => if offset >= total { Err(WindowFailure.Outside) }
            else {
                found = List.fold_until(runs, { remaining: offset, byte: Err(WindowFailure.Outside) }, |prior, run|
                    if prior.remaining < run.count { Break({ ..prior, byte: Ok(run.value) }) }
                    else { Continue({ ..prior, remaining: prior.remaining - run.count }) })
                found.byte
            }
    }

    ## Concatenate two RLE streams into a canonical run list without expanding
    ## bytes, coalescing the boundary run when both sides meet on the same byte.
    concat : List(Run), List(Run), U64 -> Try(List(Run), Failure)
    concat = |left, right, max_bytes| normalize(List.concat(left, right), max_bytes)

    ## Validate a run stream and report whether it is already canonical
    ## (no adjacent equal byte values) without expanding or reallocating.
    is_canonical : List(Run), U64 -> Try(Bool, Failure)
    is_canonical = |runs, max_bytes| match summarize(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(info) => Ok(info.input_runs == info.canonical_runs)
    }

    ## Count occurrences of a target byte across a validated RLE stream
    ## in O(runs) time without expanding bytes.
    count_value : List(Run), U8, U64 -> Try(U64, Failure)
    count_value = |runs, target, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(List.fold(runs, 0.U64, |total, run|
            if run.value == target { total + run.count } else { total }
        ))
    }

    ## True when every byte in a validated RLE stream equals `target`
    ## (vacuously true for an empty stream), in O(runs) time without expanding.
    all_equal : List(Run), U8, U64 -> Try(Bool, Failure)
    all_equal = |runs, target, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(List.all(runs, |run| run.value == target))
    }

    ## Construct a canonical RLE stream of `count` copies of `value` in O(1) time
    ## without allocating an expanded byte list.
    repeat_byte : U8, U64, U64 -> Try(List(Run), Failure)
    repeat_byte = |value, count, max_bytes| {
        if count > budget(max_bytes) { Err(OverByteBudget) }
        else if count == 0 { Ok([]) }
        else { Ok([{ value, count }]) }
    }

    ## True when `target` appears at least once in a validated RLE stream,
    ## in O(runs) time without expanding bytes.
    contains_value : List(Run), U8, U64 -> Try(Bool, Failure)
    contains_value = |runs, target, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(List.any(runs, |run| run.value == target))
    }

    ## Return the first expanded byte index of `target` in a validated RLE stream
    ## without allocating an expanded buffer.
    first_index_of : List(Run), U8, U64 -> Try([Found(U64), Missing], Failure)
    first_index_of = |runs, target, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => {
            search = List.fold_until(runs, { offset: 0.U64, result: Missing }, |state, run|
                if run.value == target { Break({ ..state, result: Found(state.offset) }) }
                else { Continue({ offset: state.offset + run.count, result: Missing }) }
            )
            Ok(search.result)
        }
    }

    ## Validate and reverse an RLE stream into canonical form without expanding bytes.
    reverse : List(Run), U64 -> Try(List(Run), Failure)
    reverse = |runs, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => {
            reversed = List.fold(runs, [], |acc, run| List.concat([run], acc))
            normalize(reversed, max_bytes)
        }
    }

    ## Transform each run's byte value via `transform` and re-normalize adjacent
    ## runs that map to the same byte, without expanding the stream.
    map_values : List(Run), (U8 -> U8), U64 -> Try(List(Run), Failure)
    map_values = |runs, transform, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => {
            mapped = List.map(runs, |run| { value: transform(run.value), count: run.count })
            normalize(mapped, max_bytes)
        }
    }

    ## Return the last expanded byte index of `target` in a validated RLE stream
    ## without allocating an expanded buffer.
    last_index_of : List(Run), U8, U64 -> Try([Found(U64), Missing], Failure)
    last_index_of = |runs, target, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => {
            search = List.fold(runs, { offset: 0.U64, result: Missing }, |state, run| {
                end = state.offset + run.count
                next_result = if run.value == target { Found(end - 1) } else { state.result }
                { offset: end, result: next_result }
            })
            Ok(search.result)
        }
    }

    ## Replace every occurrence of `from` with `to` and re-normalize adjacent runs
    ## without expanding the byte stream.
    replace_value : List(Run), U8, U8, U64 -> Try(List(Run), Failure)
    replace_value = |runs, from, to, max_bytes| map_values(runs, |b| if b == from { to } else { b }, max_bytes)

    ## Return the longest canonical run length in a validated RLE stream (0 for empty).
    max_run_len : List(Run), U64 -> Try(U64, Failure)
    max_run_len = |runs, max_bytes| match normalize(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(canonical) => Ok(List.fold(canonical, 0.U64, |best, run| if run.count > best { run.count } else { best }))
    }

    ## Count distinct byte values present in a validated RLE stream without expanding bytes.
    distinct_count : List(Run), U64 -> Try(U64, Failure)
    distinct_count = |runs, max_bytes| match decoded_len(runs, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => {
            seen = List.fold(runs, [], |acc, run|
                if List.any(acc, |b| b == run.value) { acc } else { List.append(acc, run.value) }
            )
            Ok(List.len(seen))
        }
    }

    budget : U64 -> U64
    budget = |requested| if requested < 65536 { requested } else { 65536 }
}

expect Rle.budget(128) == 128
expect Rle.budget(100000) == 65536
expect match Rle.encode([], 64) { Ok([]) => Bool.True, _ => Bool.False }
expect match Rle.encode([7, 7, 7, 2, 9, 9], 64) { Ok([{ value: 7, count: 3 }, { value: 2, count: 1 }, { value: 9, count: 2 }]) => Bool.True, _ => Bool.False }
expect match Rle.encode([1, 2, 3], 2) { Err(Rle.Failure.OverByteBudget) => Bool.True, _ => Bool.False }
expect match Rle.decoded_len([{ value: 7, count: 3 }, { value: 2, count: 2 }], 64) { Ok(5) => Bool.True, _ => Bool.False }
expect match Rle.decoded_len([{ value: 7, count: 0 }], 64) { Err(Rle.Failure.EmptyRun) => Bool.True, _ => Bool.False }
expect match Rle.decoded_len([{ value: 7, count: 5 }], 4) { Err(Rle.Failure.OverByteBudget) => Bool.True, _ => Bool.False }
expect match Rle.decode([{ value: 7, count: 3 }, { value: 2, count: 1 }, { value: 9, count: 2 }], 64) { Ok([7, 7, 7, 2, 9, 9]) => Bool.True, _ => Bool.False }
expect match Rle.decode([{ value: 4, count: 2 }, { value: 4, count: 1 }], 64) { Ok([4, 4, 4]) => Bool.True, _ => Bool.False }
expect match Rle.decode([{ value: 1, count: 0 }], 64) { Err(Rle.Failure.EmptyRun) => Bool.True, _ => Bool.False }
expect match Rle.concat([{ value: 7, count: 2 }], [{ value: 7, count: 3 }, { value: 2, count: 1 }], 64) {
    Ok([{ value: 7, count: 5 }, { value: 2, count: 1 }]) => Bool.True
    _ => Bool.False
}
expect match Rle.concat([], [{ value: 9, count: 2 }], 64) {
    Ok([{ value: 9, count: 2 }]) => Bool.True
    _ => Bool.False
}
expect match Rle.concat([{ value: 1, count: 4 }], [{ value: 2, count: 4 }], 6) {
    Err(Rle.Failure.OverByteBudget) => Bool.True
    _ => Bool.False
}
expect match Rle.is_canonical([{ value: 7, count: 3 }, { value: 2, count: 1 }], 64) {
    Ok(Bool.True) => Bool.True
    _ => Bool.False
}
expect match Rle.is_canonical([{ value: 7, count: 3 }, { value: 7, count: 1 }], 64) {
    Ok(Bool.False) => Bool.True
    _ => Bool.False
}
expect match Rle.is_canonical([{ value: 7, count: 0 }], 64) {
    Err(Rle.Failure.EmptyRun) => Bool.True
    _ => Bool.False
}
expect match Rle.count_value([{ value: 7, count: 3 }, { value: 2, count: 1 }, { value: 7, count: 2 }], 7, 64) {
    Ok(5) => Bool.True
    _ => Bool.False
}
expect match Rle.count_value([{ value: 7, count: 3 }], 9, 64) {
    Ok(0) => Bool.True
    _ => Bool.False
}
expect match Rle.all_equal([], 0, 64) {
    Ok(Bool.True) => Bool.True
    _ => Bool.False
}
expect match Rle.all_equal([{ value: 5, count: 2 }, { value: 5, count: 3 }], 5, 64) {
    Ok(Bool.True) => Bool.True
    _ => Bool.False
}
expect match Rle.all_equal([{ value: 5, count: 2 }, { value: 6, count: 1 }], 5, 64) {
    Ok(Bool.False) => Bool.True
    _ => Bool.False
}

expect match Rle.repeat_byte(42, 0, 64) { Ok([]) => Bool.True, _ => Bool.False }
expect match Rle.repeat_byte(42, 5, 64) { Ok([{ value: 42, count: 5 }]) => Bool.True, _ => Bool.False }
expect match Rle.repeat_byte(42, 10, 8) { Err(Rle.Failure.OverByteBudget) => Bool.True, _ => Bool.False }
expect match Rle.contains_value([{ value: 1, count: 3 }, { value: 9, count: 2 }], 9, 64) { Ok(Bool.True) => Bool.True, _ => Bool.False }
expect match Rle.contains_value([{ value: 1, count: 3 }], 9, 64) { Ok(Bool.False) => Bool.True, _ => Bool.False }
expect match Rle.first_index_of([{ value: 1, count: 3 }, { value: 9, count: 2 }, { value: 9, count: 1 }], 9, 64) { Ok(Found(3)) => Bool.True, _ => Bool.False }
expect match Rle.first_index_of([{ value: 1, count: 3 }], 9, 64) { Ok(Missing) => Bool.True, _ => Bool.False }
expect match Rle.reverse([{ value: 1, count: 2 }, { value: 2, count: 3 }, { value: 2, count: 1 }], 64) {
    Ok([{ value: 2, count: 4 }, { value: 1, count: 2 }]) => Bool.True
    _ => Bool.False
}
expect match Rle.map_values([{ value: 1, count: 2 }, { value: 3, count: 4 }, { value: 2, count: 1 }], |b| b % 2, 64) {
    Ok([{ value: 1, count: 6 }, { value: 0, count: 1 }]) => Bool.True
    _ => Bool.False
}

expect match Rle.last_index_of([{ value: 1, count: 3 }, { value: 9, count: 2 }, { value: 1, count: 2 }], 9, 64) {
    Ok(Found(4)) => Bool.True
    _ => Bool.False
}
expect match Rle.last_index_of([{ value: 1, count: 3 }, { value: 9, count: 2 }, { value: 1, count: 2 }], 1, 64) {
    Ok(Found(6)) => Bool.True
    _ => Bool.False
}
expect match Rle.last_index_of([{ value: 1, count: 3 }], 7, 64) {
    Ok(Missing) => Bool.True
    _ => Bool.False
}
expect match Rle.replace_value([{ value: 1, count: 2 }, { value: 2, count: 3 }, { value: 1, count: 1 }], 2, 1, 64) {
    Ok([{ value: 1, count: 6 }]) => Bool.True
    _ => Bool.False
}
expect match Rle.max_run_len([], 64) { Ok(0) => Bool.True, _ => Bool.False }
expect match Rle.max_run_len([{ value: 4, count: 2 }, { value: 4, count: 3 }, { value: 9, count: 4 }], 64) {
    Ok(5) => Bool.True
    _ => Bool.False
}
expect match Rle.distinct_count([{ value: 1, count: 2 }, { value: 9, count: 1 }, { value: 1, count: 4 }], 64) {
    Ok(2) => Bool.True
    _ => Bool.False
}
expect match Rle.distinct_count([{ value: 1, count: 0 }], 64) {
    Err(Rle.Failure.EmptyRun) => Bool.True
    _ => Bool.False
}
