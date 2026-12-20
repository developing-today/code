## Bounded sparse replacement of equal-length in-memory frames.
FrameDelta := {}.{
    Edit := { index : U64, byte : U8 }.{}
    Envelope := { size : U64, edits : List(Edit) }.{}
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

    ## Version 1, little-endian U16 frame size and edit count, then
    ## (little-endian U16 offset, U8 replacement) records.
    encode : Envelope, U64 -> Try(List(U8), Failure)
    encode = |envelope, max_bytes| {
        count = List.len(envelope.edits)
        if envelope.size > budget(max_bytes) or count > budget(max_bytes) { Err(Failure.OverBudget) }
        else if !canonical_offsets(envelope.size, envelope.edits) { Err(Failure.Malformed) }
        else {
            header = List.concat(List.prepend(write_u16(envelope.size), 1), write_u16(count))
            body = List.fold(envelope.edits, header, |out, edit| List.append(List.concat(out, write_u16(edit.index)), edit.byte))
            Ok(body)
        }
    }

    decode : List(U8), U64 -> Try(Envelope, Failure)
    decode = |bytes, max_bytes| {
        length = List.len(bytes)
        if length > 5 + 3 * budget(max_bytes) { Err(Failure.OverBudget) }
        else if length < 5 or (List.get(bytes, 0) ?? 0) != 1 { Err(Failure.Malformed) }
        else {
            size = read_u16(bytes, 1)
            count = read_u16(bytes, 3)
            if size > budget(max_bytes) or count > budget(max_bytes) { Err(Failure.OverBudget) }
            else if count > size or length != 5 + count * 3 { Err(Failure.Malformed) }
            else {
                edits = List.map_with_index(List.repeat(0.U8, count), |_, i| {
                    offset = 5 + i * 3
                    { index: read_u16(bytes, offset), byte: List.get(bytes, offset + 2) ?? 0 }
                })
                if canonical_offsets(size, edits) { Ok({ size, edits }) } else { Err(Failure.Malformed) }
            }
        }
    }


    ## Apply only to a frame of the declared size. The caller supplies
    ## the actual base; size is a consistency check, not identification.
    apply_envelope : List(U8), Envelope, U64 -> Try(List(U8), Failure)
    apply_envelope = |old, envelope, max_bytes| {
        limit = budget(max_bytes)
        if List.len(old) > limit or envelope.size > limit { Err(Failure.OverBudget) }
        else if List.len(old) != envelope.size { Err(Failure.LengthMismatch) }
        else { apply(old, envelope.edits, limit) }
    }

    decode_and_apply : List(U8), List(U8), U64 -> Try(List(U8), Failure)
    decode_and_apply = |old, bytes, max_bytes| {
        if List.len(old) > budget(max_bytes) { Err(Failure.OverBudget) }
        else { match decode(bytes, max_bytes) {
            Err(reason) => Err(reason)
            Ok(envelope) => apply_envelope(old, envelope, max_bytes)
        } }
    }

}

budget : U64 -> U64
budget = |requested| if requested < 4096 { requested } else { 4096 }

write_u16 : U64 -> List(U8)
write_u16 = |value| [U64.to_u8_wrap(value % 256), U64.to_u8_wrap(value / 256)]

read_u16 : List(U8), U64 -> U64
read_u16 = |bytes, offset| U8.to_u64(List.get(bytes, offset) ?? 0) +
    256 * U8.to_u64(List.get(bytes, offset + 1) ?? 0)

canonical_offsets : U64, List(FrameDelta.Edit) -> Bool
canonical_offsets = |size, edits| {
    if List.len(edits) > size { Bool.False }
    else {
        checked = List.fold(edits, Ok(0.U64), |prior, edit| match prior {
            Err(_) => Err(Invalid)
            Ok(next) => if edit.index < next or edit.index >= size { Err(Invalid) } else { Ok(edit.index + 1) }
        })
        match checked {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }
}
