import codec.FrameDelta

DeltaConsumer := {}.{}

no_edits : List(U8), List(U8), U64 -> Bool
no_edits = |old, next, limit| match FrameDelta.between(old, next, limit) {
    Ok(edits) => List.len(edits) == 0
    Err(_) => Bool.False
}

applies : List(U8), List(FrameDelta.Edit), U64, List(U8) -> Bool
applies = |old, edits, limit, expected| match FrameDelta.apply(old, edits, limit) {
    Ok(next) => next == expected
    Err(_) => Bool.False
}

expect no_edits([], [], 0)
expect no_edits([1, 2, 3], [1, 2, 3], 3)
expect applies([1, 2, 3], [], 3, [1, 2, 3])
expect {
    old = [3.U8, 5, 7, 9]
    next = [0.U8, 5, 10, 255]
    match FrameDelta.between(old, next, 4) {
        Ok(edits) => List.map(edits, |e| e.index) == [0, 2, 3] and applies(old, edits, 4, next)
        _ => Bool.False
    }
}
expect match FrameDelta.between([0], [0, 1], 2) {
    Err(FrameDelta.Failure.LengthMismatch) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.between([0, 1], [0, 1], 1) {
    Err(FrameDelta.Failure.OverBudget) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.apply([0, 1], [{ index: 0, byte: 7 }, { index: 0, byte: 8 }], 2) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.apply([0, 1], [{ index: 1, byte: 7 }, { index: 0, byte: 8 }], 2) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match (FrameDelta.apply([0, 1], [{ index: 2, byte: 7 }], 2),
    FrameDelta.apply([0, 1], [{ index: 1, byte: 1 }], 2)) {
    (Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.Malformed)) => Bool.True
    _ => Bool.False
}
expect {
    exact = List.repeat(0.U8, 4096)
    above = List.append(exact, 0)
    match FrameDelta.between(above, above, 10000) {
        Err(FrameDelta.Failure.OverBudget) => applies(exact, [{ index: 4095, byte: 1 }], 10000,
            List.append(List.take_first(exact, 4095), 1))
        _ => Bool.False
    }
}

wire_is : FrameDelta.Envelope, U64, List(U8) -> Bool
wire_is = |frame, limit, expected| match FrameDelta.encode(frame, limit) {
    Ok(bytes) => bytes == expected
    Err(_) => Bool.False
}

small : FrameDelta.Envelope
small = { size: 4, edits: [{ index: 0, byte: 3 }, { index: 3, byte: 255 }] }

expect wire_is({ size: 0, edits: [] }, 0, [1, 0, 0, 0, 0])
expect wire_is(small, 4, [1, 4, 0, 2, 0, 0, 0, 3, 3, 0, 255])
expect wire_is({ size: 258, edits: [{ index: 257, byte: 42 }] }, 300, [1, 2, 1, 1, 0, 1, 1, 42])
expect match FrameDelta.decode([1, 4, 0, 2, 0, 0, 0, 3, 3, 0, 255], 4) {
    Ok(frame) => frame.size == 4 and applies([0, 1, 2, 3], frame.edits, 4, [3, 1, 2, 255])
    _ => Bool.False
}
expect match (FrameDelta.decode([1, 4, 0, 1, 0, 0, 0], 4), FrameDelta.decode([1, 4, 0, 0, 0, 7], 4)) {
    (Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.Malformed)) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.decode([2, 0, 0, 0, 0], 0) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.decode([1, 0, 16, 0, 0], 4095) {
    Err(FrameDelta.Failure.OverBudget) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.decode([1, 4, 0, 2, 0, 3, 0, 5, 0, 0, 6], 4) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.encode({ size: 2, edits: [{ index: 0, byte: 0 }, { index: 0, byte: 1 }] }, 2) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.decode(List.repeat(1, 12294), 10000) {
    Err(FrameDelta.Failure.OverBudget) => Bool.True
    _ => Bool.False
}

expect match FrameDelta.apply_envelope([0, 1, 2, 3], small, 4) {
    Ok(next) => next == [3, 1, 2, 255]
    _ => Bool.False
}
expect match FrameDelta.apply_envelope([0, 1, 2, 3, 4], small, 5) {
    Err(FrameDelta.Failure.LengthMismatch) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.apply_envelope([0, 1, 2], { size: 4, edits: [] }, 4) {
    Err(FrameDelta.Failure.LengthMismatch) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.apply_envelope([0, 1, 2, 3], small, 3) {
    Err(FrameDelta.Failure.OverBudget) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.decode_and_apply([0, 1, 2, 3], [1, 4, 0, 2, 0, 0, 0, 3, 3, 0, 255], 4) {
    Ok(next) => next == [3, 1, 2, 255]
    _ => Bool.False
}
expect match (FrameDelta.decode_and_apply([0, 1], [1, 2, 0, 1, 0, 1, 0, 1], 2),
    FrameDelta.decode_and_apply([0, 1], [1, 2, 0, 0, 0, 0], 2)) {
    (Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.Malformed)) => Bool.True
    _ => Bool.False
}

expect {
    old = [10.U8, 20, 30, 40]
    first = [{ index: 0, byte: 11 }, { index: 1, byte: 21 }]
    second = [{ index: 0, byte: 10 }, { index: 1, byte: 22 }, { index: 3, byte: 41 }]
    match FrameDelta.compose(old, first, second, 4) {
        Ok(edits) => List.map(edits, |edit| (edit.index, edit.byte)) == [(1, 22), (3, 41)]
            and applies(old, edits, 4, [10, 22, 30, 41])
        Err(_) => Bool.False
    }
}
expect match FrameDelta.compose([0], [{ index: 0, byte: 1 }], [{ index: 0, byte: 0 }], 1) {
    Ok(edits) => List.is_empty(edits)
    Err(_) => Bool.False
}
expect match FrameDelta.compose([], [], [], 0) {
    Ok(edits) => List.is_empty(edits)
    Err(_) => Bool.False
}
expect match FrameDelta.compose([0], [{ index: 0, byte: 1 }], [{ index: 0, byte: 1 }], 1) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.compose([0], [{ index: 0, byte: 0 }], [], 1) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.compose([0], [], [{ index: 1, byte: 1 }], 1) {
    Err(FrameDelta.Failure.Malformed) => Bool.True
    _ => Bool.False
}
expect match FrameDelta.compose([0, 1], [], [], 1) {
    Err(FrameDelta.Failure.OverBudget) => Bool.True
    _ => Bool.False
}

expect {
    measurement_old = List.repeat(0.U8, 12)
    measurement_next = List.append(List.take_first(measurement_old, 11), 1)
    match (
        FrameDelta.measure_between(measurement_old, measurement_next, 12),
        FrameDelta.encode_between(measurement_old, measurement_next, 12),
    ) {
        (Ok(measured), Ok(wire)) => match measured.smaller {
            FrameDelta.Storage.Sparse => measured.raw_bytes == 12 and measured.sparse_bytes == 8
                and measured.changed == 1 and measured.sparse_bytes == List.len(wire)
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match (
    FrameDelta.measure_between([0, 0, 0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 1], 8),
    FrameDelta.measure_between([], [], 0),
    FrameDelta.measure_between([0, 0], [1, 1], 1),
    FrameDelta.measure_between([0], [0, 1], 2),
) {
    (Ok(equal_size), Ok(empty_size), Err(FrameDelta.Failure.OverBudget), Err(FrameDelta.Failure.LengthMismatch)) =>
        match (equal_size.smaller, empty_size.smaller) {
            (FrameDelta.Storage.Raw, FrameDelta.Storage.Raw) =>
                equal_size.raw_bytes == equal_size.sparse_bytes and empty_size.raw_bytes == 0
                and empty_size.sparse_bytes == 5 and empty_size.changed == 0
            _ => Bool.False
        }
    _ => Bool.False
}

measurement_case : U64 -> Bool
measurement_case = |seed| {
    size = seed % 33
    base_bytes = List.map_with_index(List.repeat(0.U8, size), |_, at|
        U64.to_u8_wrap((at * 17 + seed) % 256))
    target_bytes = List.map_with_index(base_bytes, |byte, at|
        if (at * 7 + seed) % 11 < seed / 26 {
            if byte == 255 { 0 } else { byte + 1 }
        } else { byte })
    match (
        FrameDelta.measure_between(base_bytes, target_bytes, size),
        FrameDelta.encode_between(base_bytes, target_bytes, size),
        FrameDelta.between(base_bytes, target_bytes, size),
    ) {
        (Ok(measured), Ok(wire), Ok(edits)) => {
            expected_choice = match measured.smaller {
                FrameDelta.Storage.Raw => List.len(wire) >= size
                FrameDelta.Storage.Sparse => List.len(wire) < size
            }
            measured.raw_bytes == size and measured.sparse_bytes == List.len(wire)
                and measured.changed == List.len(edits) and expected_choice
                and match FrameDelta.decode_and_apply(base_bytes, wire, size) {
                    Ok(rebuilt) => rebuilt == target_bytes
                    Err(_) => Bool.False
                }
        }
        _ => Bool.False
    }
}

expect List.all(List.map_with_index(List.repeat(Bool.True, 256), |_, index| index), measurement_case)

expect {
    slice_base_bytes = [10.U8, 20, 30, 40, 50]
    slice_delta_edits = [{ index: 0, byte: 11 }, { index: 2, byte: 31 }, { index: 4, byte: 51 }]
    match (
        FrameDelta.apply_window(slice_base_bytes, slice_delta_edits, 1, 3, 5),
        FrameDelta.apply_window(slice_base_bytes, slice_delta_edits, 5, 0, 5),
        FrameDelta.apply_window(slice_base_bytes, slice_delta_edits, 4, 2, 5),
        FrameDelta.apply_window(slice_base_bytes, slice_delta_edits, 1, 1, 4),
        FrameDelta.apply_window(slice_base_bytes, [{ index: 4, byte: 50 }], 0, 1, 5),
    ) {
        (Ok([20, 31, 40]), Ok([]), Err(FrameDelta.WindowFailure.Outside),
            Err(FrameDelta.WindowFailure.InvalidDelta(FrameDelta.Failure.OverBudget)),
            Err(FrameDelta.WindowFailure.InvalidDelta(FrameDelta.Failure.Malformed))) => Bool.True
        _ => Bool.False
    }
}

window_matches_reconstructed : U64 -> Bool
window_matches_reconstructed = |edit_mask| {
    parity_frame_before = [8.U8, 44, 100, 0, 254, 127]
    inc_bits = [1.U64, 2, 4, 8, 16, 32]
    parity_frame_after = List.map_with_index(parity_frame_before, |sample, i|
        if edit_mask / (List.get(inc_bits, i) ?? 1) % 2 == 0 { sample } else { sample + 1 })
    match FrameDelta.between(parity_frame_before, parity_frame_after, 6) {
        Err(_) => Bool.False
        Ok(parity_edits) => match (
            FrameDelta.apply(parity_frame_before, parity_edits, 6),
            FrameDelta.encode({ size: 6, edits: parity_edits }, 6),
        ) {
            (Ok(reconstructed_frame), Ok(encoded_frame_delta)) => reconstructed_frame == parity_frame_after
                and List.all([0.U64, 1, 2, 3, 4, 5, 6], |window_offset|
                    List.all([0.U64, 1, 2, 3, 4, 5, 6], |window_length|
                        if window_offset + window_length > 6 { Bool.True }
                        else { match (
                            FrameDelta.apply_window(parity_frame_before, parity_edits, window_offset, window_length, 6),
                            FrameDelta.decode_and_apply_window(parity_frame_before, encoded_frame_delta, window_offset, window_length, 6),
                        ) {
                            (Ok(window_bytes), Ok(encoded_window_bytes)) => window_bytes == encoded_window_bytes
                                and window_bytes == List.take_first(List.drop_first(reconstructed_frame, window_offset), window_length)
                            _ => Bool.False
                        } }))
            _ => Bool.False
        }
    }
}

expect List.all(List.map_with_index(List.repeat(Bool.True, 64), |_, i| i), window_matches_reconstructed)

expect {
    encoded_window_base = [10.U8, 20, 30]
    encoded_window_wire = [1.U8, 3, 0, 2, 0, 0, 0, 11, 2, 0, 31]
    match (
        FrameDelta.decode_and_apply_window(encoded_window_base, encoded_window_wire, 1, 2, 3),
        FrameDelta.decode_and_apply_window([10, 20], encoded_window_wire, 1, 1, 3),
        FrameDelta.decode_and_apply_window([10, 20, 31], encoded_window_wire, 0, 1, 3),
        FrameDelta.decode_and_apply_window(encoded_window_base, encoded_window_wire, 3, 1, 3),
        FrameDelta.decode_and_apply_window(encoded_window_base, List.append(encoded_window_wire, 0), 0, 1, 3),
    ) {
        (Ok([20, 31]), Err(FrameDelta.WindowFailure.InvalidDelta(FrameDelta.Failure.LengthMismatch)),
            Err(FrameDelta.WindowFailure.InvalidDelta(FrameDelta.Failure.Malformed)), Err(FrameDelta.WindowFailure.Outside),
            Err(FrameDelta.WindowFailure.InvalidDelta(_))) => Bool.True
        _ => Bool.False
    }
}

expect {
    base : List(U8)
    base = [7, 3, 9, 1]
    edits : List(FrameDelta.Edit)
    edits = [{ index: 0, byte: 8 }, { index: 3, byte: 4 }]
    match (FrameDelta.apply(base, edits, 4), FrameDelta.reverse_edits(base, edits, 4)) {
        (Ok(updated), Ok(undo_edits)) => match (undo_edits, FrameDelta.apply(updated, undo_edits, 4)) {
            ([{ index: 0, byte: 7 }, { index: 3, byte: 1 }], Ok(restored)) => restored == base
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect match (
    FrameDelta.reverse_edits([1, 2], [], 2),
    FrameDelta.reverse_edits([1, 2], [{ index: 0, byte: 1 }], 2),
    FrameDelta.reverse_edits([1, 2], [{ index: 2, byte: 9 }], 2),
    FrameDelta.reverse_edits([1, 2], [{ index: 1, byte: 9 }, { index: 0, byte: 9 }], 2),
    FrameDelta.reverse_edits([1, 2], [], 1),
) {
    (Ok([]), Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.Malformed),
        Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.OverBudget)) => Bool.True
    _ => Bool.False
}

# Independently enumerate all binary three-byte before/after frames.
# The checked inverse must agree with a fresh diff in the other direction.
expect {
    samples : List(List(U8))
    samples = [[0, 0, 0], [0, 0, 1], [0, 1, 0], [0, 1, 1], [1, 0, 0], [1, 0, 1], [1, 1, 0], [1, 1, 1]]
    List.all(samples, |before| List.all(samples, |after| match FrameDelta.between(before, after, 3) {
        Err(_) => Bool.False
        Ok(forward) => match (FrameDelta.reverse_edits(before, forward, 3), FrameDelta.between(after, before, 3)) {
            (Ok(inverse), Ok(direct)) => {
                edit_pairs = |edits| List.map(edits, |edit| (edit.index, edit.byte))
                edit_pairs(inverse) == edit_pairs(direct)
                    and match FrameDelta.apply(after, inverse, 3) {
                        Ok(restored) => restored == before
                        Err(_) => Bool.False
                    }
            }
            _ => Bool.False
        }
    }))
}

## Frame length, edit count and edit offset each cross a wire-size boundary.
expect {
    List.all([127.U64, 128, 129], |size| {
        before = List.repeat(0.U8, size)
        all_changed = List.repeat(1.U8, size)
        last_changed = List.append(List.take_first(before, size - 1), 1)
        match (
            FrameDelta.measure_between(before, all_changed, size),
            FrameDelta.encode_between(before, all_changed, size),
            FrameDelta.measure_between(before, last_changed, size),
            FrameDelta.encode_between(before, last_changed, size),
        ) {
            (Ok(dense), Ok(dense_wire), Ok(sparse), Ok(sparse_wire)) =>
                match (dense.smaller, sparse.smaller) {
                    (FrameDelta.Storage.Raw, FrameDelta.Storage.Sparse) =>
                        dense.changed == size and sparse.changed == 1
                        and dense.raw_bytes == size and sparse.raw_bytes == size
                        and dense.sparse_bytes == List.len(dense_wire)
                        and sparse.sparse_bytes == List.len(sparse_wire)
                    _ => Bool.False
                }
            _ => Bool.False
        }
    })
}
