## Bounded sparse replacement of equal-length in-memory frames.
FrameDelta := {}.{
    Edit := { index : U64, byte : U8 }.{}
    Failure := [LengthMismatch, OverBudget, Malformed].{}

    ## Create sorted replacement entries for changed bytes only.
    between : List(U8), List(U8), U64 -> Try(List(Edit), Failure)
    between = |old, next, max_bytes| {
        limit = budget(max_bytes)
        size = List.len(old)
        if size > limit or List.len(next) > limit { Err(Failure.OverBudget) }
        else if size != List.len(next) { Err(Failure.LengthMismatch) }
        else {
            edits = List.fold_with_index(next, [], |out, byte, i| {
                if (List.get(old, i) ?? byte) == byte { out }
                else { List.append(out, { index: i, byte }) }
            })
            Ok(edits)
        }
    }

    ## Decline a whole malformed edit set before building its result.
    apply : List(U8), List(Edit), U64 -> Try(List(U8), Failure)
    apply = |old, edits, max_bytes| {
        limit = budget(max_bytes)
        size = List.len(old)
        count = List.len(edits)
        if size > limit or count > limit { Err(Failure.OverBudget) }
        else if count > size { Err(Failure.Malformed) }
        else {
            checked = List.fold(edits, Ok(0.U64), |prior, edit| match prior {
                Err(reason) => Err(reason)
                Ok(next_index) => {
                    if edit.index < next_index or edit.index >= size { Err(Failure.Malformed) }
                    else { match List.get(old, edit.index) {
                        Err(_) => Err(Failure.Malformed)
                        Ok(previous) => if previous == edit.byte { Err(Failure.Malformed) }
                            else { Ok(edit.index + 1) }
                    } }
                }
            })
            match checked {
                Err(reason) => Err(reason)
                Ok(_) => {
                    built = List.fold_with_index(old, { cursor: 0.U64, bytes: [] }, |acc, byte, i| {
                        match List.get(edits, acc.cursor) {
                            Ok(edit) => if edit.index == i {
                                { cursor: acc.cursor + 1, bytes: List.append(acc.bytes, edit.byte) }
                            } else { { ..acc, bytes: List.append(acc.bytes, byte) } }
                            Err(_) => { ..acc, bytes: List.append(acc.bytes, byte) }
                        }
                    })
                    Ok(built.bytes)
                }
            }
        }
    }
}

budget : U64 -> U64
budget = |requested| if requested < 4096 { requested } else { 4096 }
