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
    apply = |old, edits, max_bytes| match check_edits(old, edits, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(build_slice(old, edits, 0))
    }

    ## Prepare an undo delta against the frame that applying edits would
    ## produce. The caller still owns history and picks the correct frame.
    ## Validate all edits without building the full resulting frame.
    reverse_edits : List(U8), List(Edit), U64 -> Try(List(Edit), Failure)
    reverse_edits = |old, edits, max_bytes| match check_edits(old, edits, max_bytes) {
        Err(reason) => Err(reason)
        Ok(_) => Ok(List.map(edits, |edit|
            { index: edit.index, byte: List.get(old, edit.index) ?? edit.byte }))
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

    Storage := [Raw, Sparse].{}
    Measurement := { raw_bytes : U64, sparse_bytes : U64, changed : U64, smaller : Storage }.{}

    ## Compare payload sizes without allocating edits or a wire buffer.
    ## This excludes any caller framing. Ties favor the independent raw frame.
    measure_between : List(U8), List(U8), U64 -> Try(Measurement, Failure)
    measure_between = |old, next, max_bytes| {
        limit = budget(max_bytes)
        raw_bytes = List.len(old)
        if raw_bytes > limit or List.len(next) > limit { Err(Failure.OverBudget) }
        else if raw_bytes != List.len(next) { Err(Failure.LengthMismatch) }
        else {
            changed = List.fold_with_index(next, 0.U64, |count, byte, index|
                if (List.get(old, index) ?? byte) != byte { count + 1 } else { count })
            sparse_bytes = wire_size(changed)
            smaller = if sparse_bytes < raw_bytes { Storage.Sparse } else { Storage.Raw }
            Ok({ raw_bytes, sparse_bytes, changed, smaller })
        }
    }

    ## Wire byte length of an encoded envelope holding `edits`.
    encoded_len : List(Edit) -> U64
    encoded_len = |edits| wire_size(List.len(edits))

    ## True when a delta carries no byte replacements.
    is_noop : List(Edit) -> Bool
    is_noop = |edits| List.is_empty(edits)

    ## Number of byte replacements in a delta.
    changed_count : List(Edit) -> U64
    changed_count = |edits| List.len(edits)

    ## Compute the exact inverse delta against `old` so callers can rewind
    ## an applied frame without retaining a full copy of `old`.
    invert : List(U8), List(Edit), U64 -> Try(List(Edit), Failure)
    invert = |old, edits, max_bytes| {
        limit = budget(max_bytes)
        size = List.len(old)
        count = List.len(edits)
        if size > limit or count > limit { Err(Failure.OverBudget) }
        else if count > size { Err(Failure.Malformed) }
        else {
            built = List.fold_until(edits, Ok({ next_index: 0.U64, inverted: List.with_capacity(count) }), |prior, edit| match prior {
                Err(reason) => Break(Err(reason))
                Ok(acc) => {
                    if edit.index < acc.next_index or edit.index >= size { Break(Err(Failure.Malformed)) }
                    else { match List.get(old, edit.index) {
                        Err(_) => Break(Err(Failure.Malformed))
                        Ok(previous) => if previous == edit.byte { Break(Err(Failure.Malformed)) }
                            else { Continue(Ok({
                                next_index: edit.index + 1,
                                inverted: List.append(acc.inverted, { index: edit.index, byte: previous }),
                            })) }
                    } }
                }
            })
            match built {
                Err(reason) => Err(reason)
                Ok(acc) => Ok(acc.inverted)
            }
        }
    }

    ## Collapse two successive edit lists against their actual base.
    ## Validate the second list against the intermediate frame.
    compose : List(U8), List(Edit), List(Edit), U64 -> Try(List(Edit), Failure)
    compose = |old, first, second, max_bytes| match apply(old, first, max_bytes) {
        Err(reason) => Err(reason)
        Ok(intermediate) => match apply(intermediate, second, max_bytes) {
            Err(reason) => Err(reason)
            Ok(final_frame) => between(old, final_frame, max_bytes)
        }
    }

    ## Compute and encode the sparse frame delta between `old` and `next` in one step.
    encode_between : List(U8), List(U8), U64 -> Try(List(U8), Failure)
    encode_between = |old, next, max_bytes| match between(old, next, max_bytes) {
        Err(reason) => Err(reason)
        Ok(edits) => encode({ size: List.len(old), edits }, max_bytes)
    }

    WindowFailure := [InvalidDelta(Failure), Outside].{}

    ## Validate every edit against the actual caller-supplied base,
    ## then rebuild only the specified half-open output window.
    apply_window : List(U8), List(Edit), U64, U64, U64 -> Try(List(U8), WindowFailure)
    apply_window = |old, edits, offset, length, max_bytes| match check_edits(old, edits, max_bytes) {
        Err(reason) => Err(WindowFailure.InvalidDelta(reason))
        Ok(_) => {
            size = List.len(old)
            if offset > size or length > size - offset { Err(WindowFailure.Outside) }
            else {
                slice = List.take_first(List.drop_first(old, offset), length)
                relevant = List.keep_if(edits, |edit| edit.index >= offset and edit.index < offset + length)
                Ok(build_slice(slice, relevant, offset))
            }
        }
    }

    ## Read a v1 envelope and return only the requested reconstructed bytes.
    ## A matching declared base length still does not identify the base.
    decode_and_apply_window : List(U8), List(U8), U64, U64, U64 -> Try(List(U8), WindowFailure)
    decode_and_apply_window = |old, encoded_delta, offset, length, max_bytes| {
        if List.len(old) > budget(max_bytes) { Err(WindowFailure.InvalidDelta(Failure.OverBudget)) }
        else { match decode(encoded_delta, max_bytes) {
            Err(reason) => Err(WindowFailure.InvalidDelta(reason))
            Ok(envelope) => if List.len(old) != envelope.size { Err(WindowFailure.InvalidDelta(Failure.LengthMismatch)) }
                else { apply_window(old, envelope.edits, offset, length, max_bytes) }
        } }
    }

    ## True when an envelope contains no byte replacements.
    envelope_is_noop : Envelope -> Bool
    envelope_is_noop = |envelope| List.is_empty(envelope.edits)

    ## Encoded wire byte length for `envelope` (`5 + 3 * len(edits)`).
    envelope_wire_len : Envelope -> U64
    envelope_wire_len = |envelope| wire_size(List.len(envelope.edits))

    ## True when sparse delta encoding is strictly smaller than storing raw bytes.
    prefers_sparse : Measurement -> Bool
    prefers_sparse = |m| match m.smaller {
        Storage.Sparse => Bool.True
        Storage.Raw => Bool.False
    }

    ## Number of bytes saved by sparse encoding relative to raw storage (`0` when raw is smaller or equal).
    bytes_saved : Measurement -> U64
    bytes_saved = |m| if m.raw_bytes > m.sparse_bytes { m.raw_bytes - m.sparse_bytes } else { 0 }

}

check_edits : List(U8), List(FrameDelta.Edit), U64 -> Try(U64, FrameDelta.Failure)
check_edits = |old, edits, max_bytes| {
    limit = budget(max_bytes)
    size = List.len(old)
    count = List.len(edits)
    if size > limit or count > limit { Err(FrameDelta.Failure.OverBudget) }
    else if count > size { Err(FrameDelta.Failure.Malformed) }
    else {
        List.fold_until(edits, Ok(0.U64), |prior, edit| match prior {
            Err(reason) => Break(Err(reason))
            Ok(next_index) => if edit.index < next_index or edit.index >= size { Break(Err(FrameDelta.Failure.Malformed)) }
                else { match List.get(old, edit.index) {
                    Err(_) => Break(Err(FrameDelta.Failure.Malformed))
                    Ok(previous) => if previous == edit.byte { Break(Err(FrameDelta.Failure.Malformed)) }
                        else { Continue(Ok(edit.index + 1)) }
                } }
        })
    }
}

build_slice : List(U8), List(FrameDelta.Edit), U64 -> List(U8)
build_slice = |source, edits, offset| {
    built = List.fold_with_index(source, { cursor: 0.U64, bytes: List.with_capacity(List.len(source)) }, |acc, byte, i| {
        match List.get(edits, acc.cursor) {
            Ok(edit) => if edit.index == i + offset {
                { cursor: acc.cursor + 1, bytes: List.append(acc.bytes, edit.byte) }
            } else { { ..acc, bytes: List.append(acc.bytes, byte) } }
            Err(_) => { ..acc, bytes: List.append(acc.bytes, byte) }
        }
    })
    built.bytes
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
        checked = List.fold_until(edits, Ok(0.U64), |prior, edit| match prior {
            Err(_) => Break(Err(Invalid))
            Ok(next) => if edit.index < next or edit.index >= size { Break(Err(Invalid)) } else { Continue(Ok(edit.index + 1)) }
        })
        match checked {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
    }
}

expect FrameDelta.is_noop([]) == Bool.True
expect FrameDelta.encoded_len([]) == 5
expect FrameDelta.encoded_len([{ index: 1, byte: 9 }, { index: 3, byte: 7 }]) == 11
expect FrameDelta.changed_count([{ index: 1, byte: 9 }]) == 1
expect match FrameDelta.between([1, 2, 3, 4], [1, 9, 3, 7], 64) {
    Ok(edits) => match FrameDelta.invert([1, 2, 3, 4], edits, 64) {
        Ok(rev) => match FrameDelta.apply([1, 9, 3, 7], rev, 64) {
            Ok(out) => out == [1, 2, 3, 4]
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}
expect match FrameDelta.encode_between([10, 20, 30], [10, 25, 30], 64) {
    Ok(wire) => List.len(wire) == 8 and match FrameDelta.decode_and_apply([10, 20, 30], wire, 64) {
        Ok(out) => out == [10, 25, 30]
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

wire_size : U64 -> U64
wire_size = |count| 5 + count * 3

expect FrameDelta.envelope_is_noop({ size: 8, edits: [] }) == Bool.True
expect FrameDelta.envelope_is_noop({ size: 8, edits: [{ index: 0, byte: 1 }] }) == Bool.False
expect FrameDelta.envelope_wire_len({ size: 8, edits: [] }) == 5
expect FrameDelta.envelope_wire_len({ size: 8, edits: [{ index: 0, byte: 1 }, { index: 2, byte: 3 }] }) == 11
expect FrameDelta.prefers_sparse({ raw_bytes: 32, sparse_bytes: 8, changed: 1, smaller: FrameDelta.Storage.Sparse }) == Bool.True
expect FrameDelta.prefers_sparse({ raw_bytes: 4, sparse_bytes: 8, changed: 1, smaller: FrameDelta.Storage.Raw }) == Bool.False
expect FrameDelta.bytes_saved({ raw_bytes: 32, sparse_bytes: 8, changed: 1, smaller: FrameDelta.Storage.Sparse }) == 24
expect FrameDelta.bytes_saved({ raw_bytes: 4, sparse_bytes: 8, changed: 1, smaller: FrameDelta.Storage.Raw }) == 0
