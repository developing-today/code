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

expect {
    summary_runs : List(Rle.Run)
    summary_runs = [{ value: 7, count: 2 }, { value: 7, count: 1 }, { value: 9, count: 4 }, { value: 7, count: 2 }]
    match (
        Rle.summarize(summary_runs, 9),
        Rle.normalize(summary_runs, 9),
        Rle.summarize([], 0),
        Rle.summarize(summary_runs, 8),
        Rle.summarize([{ value: 7, count: 2 }, { value: 7, count: 0 }], 9),
    ) {
        (Ok(run_summary), Ok(canonical), Ok(empty_summary), Err(Rle.Failure.OverByteBudget), Err(Rle.Failure.EmptyRun)) =>
            run_summary.expanded_bytes == 9 and run_summary.input_runs == 4 and run_summary.canonical_runs == 3
            and run_summary.canonical_runs == List.len(canonical)
            and empty_summary.expanded_bytes == 0 and empty_summary.input_runs == 0 and empty_summary.canonical_runs == 0
        _ => Bool.False
    }
}

expect {
    rle_masks = List.map_with_index(List.repeat(Bool.True, 32), |_, i| i)
    List.all(rle_masks, |mask| {
        a = U64.to_u8_wrap(mask % 2)
        b = U64.to_u8_wrap((mask / 2) % 2)
        c = U64.to_u8_wrap((mask / 4) % 2)
        d = U64.to_u8_wrap((mask / 8) % 2)
        e = U64.to_u8_wrap((mask / 16) % 2)
        expanded_fixture = [a, a, b, c, c, d, e, e]
        source_runs : List(Rle.Run)
        source_runs = [{ value: a, count: 2 }, { value: b, count: 1 }, { value: c, count: 2 },
            { value: d, count: 1 }, { value: e, count: 2 }]
        match (Rle.summarize(source_runs, 8), Rle.encode(expanded_fixture, 8), Rle.summarize(source_runs, 7)) {
            (Ok(summary), Ok(expected_runs), Err(Rle.Failure.OverByteBudget)) =>
                summary.expanded_bytes == 8 and summary.input_runs == 5 and summary.canonical_runs == List.len(expected_runs)
            _ => Bool.False
        }
    })
}
