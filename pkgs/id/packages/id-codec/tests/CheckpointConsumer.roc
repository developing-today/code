import codec.FrameDelta
import codec.Rle

CheckpointConsumer := {}.{}

expect {
    checkpoint = List.repeat(0.U8, 16)
    changed = List.append(List.take_first(checkpoint, 15), 42)
    match (Rle.encode(checkpoint, 16), FrameDelta.measure_between(checkpoint, changed, 16)) {
        (Ok(runs), Ok(measured)) => match (measured.smaller, Rle.decode(runs, 16),
            FrameDelta.encode_between(checkpoint, changed, 16)) {
            (FrameDelta.Storage.Sparse, Ok(base), Ok(wire)) =>
                List.len(runs) == 1 and measured.sparse_bytes == List.len(wire)
                and match (
                    FrameDelta.decode_and_apply(base, wire, 16),
                    FrameDelta.decode_and_apply(List.take_first(base, 15), wire, 16),
                ) {
                    (Ok(restored), Err(FrameDelta.Failure.LengthMismatch)) => restored == changed
                    _ => Bool.False
                }
            _ => Bool.False
        }
        _ => Bool.False
    }
}

expect {
    window_initial : List(U8)
    window_initial = [0, 0, 1, 2, 3, 0]
    window_intermediate : List(U8)
    window_intermediate = [7, 0, 1, 8, 3, 0]
    window_final : List(U8)
    window_final = [0, 0, 4, 8, 3, 9]
    match (
        Rle.encode(window_initial, 6),
        FrameDelta.between(window_initial, window_intermediate, 6),
        FrameDelta.between(window_intermediate, window_final, 6),
    ) {
        (Ok(checkpoint_runs), Ok(first_edits), Ok(second_edits)) => match Rle.decode(checkpoint_runs, 6) {
            Err(_) => Bool.False
            Ok(restored_base) => match (
                FrameDelta.compose(restored_base, first_edits, second_edits, 6),
                FrameDelta.apply(restored_base, first_edits, 6),
                FrameDelta.encode_between(restored_base, window_final, 6),
            ) {
                (Ok(composed_edits), Ok(restored_middle), Ok(encoded_final)) => match (
                    FrameDelta.apply(restored_middle, second_edits, 6),
                    FrameDelta.apply_window(restored_base, composed_edits, 1, 4, 6),
                    FrameDelta.decode_and_apply_window(restored_base, encoded_final, 1, 4, 6),
                ) {
                    (Ok(replayed_final), Ok(projected_window), Ok(wire_window)) =>
                        replayed_final == window_final and List.len(composed_edits) == 3
                        and projected_window == [0, 4, 8, 3] and wire_window == projected_window
                    _ => Bool.False
                }
                _ => Bool.False
            }
        }
        _ => Bool.False
    }
}
