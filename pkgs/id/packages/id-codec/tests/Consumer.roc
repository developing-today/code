import codec.ByteHeader
import codec.Checksum
import codec.Rle

Consumer := {}.{}

expect match Rle.encode([0, 0, 255, 255, 0], 5) {
    Ok(runs) => List.map(runs, |r| (r.value, r.count)) == [(0, 2), (255, 2), (0, 1)]
    _ => Bool.False
}

expect {
    samples = List.map_with_index(List.repeat(0.U64, 130), |_, length|
        List.map_with_index(List.repeat(0.U8, length), |_, index| U64.to_u8_wrap((index / 3 + length) % 7))
    )
    List.all(samples, |bytes| match Rle.encode(bytes, List.len(bytes)) {
        Err(_) => Bool.False
        Ok(runs) => match Rle.decode(runs, List.len(bytes)) {
            Err(_) => Bool.False
            Ok(roundtrip) => roundtrip == bytes
        }
    })
}

expect match (
    Rle.decode([{ value: 1, count: 2 }, { value: 1, count: 1 }], 3),
    Rle.decode([{ value: 1, count: 1 }, { value: 5, count: 0 }], 4),
    Rle.decode([{ value: 2, count: 18446744073709551615 }], 18446744073709551615),
    Rle.encode([1], 0),
) {
    (Ok([1, 1, 1]), Err(EmptyRun), Err(OverByteBudget), Err(OverByteBudget)) => Bool.True
    _ => Bool.False
}

expect match (
    Rle.decode([{ value: 0, count: 65536 }], 65536),
    Rle.decode([{ value: 0, count: 65537 }], 65537),
    Rle.decode([{ value: 1, count: 5 }, { value: 2, count: 4 }], 8),
    Rle.decode([], 0),
) {
    (Ok(exact), Err(OverByteBudget), Err(OverByteBudget), Ok([])) => List.len(exact) == 65536
    _ => Bool.False
}

expect match Rle.normalize([
    { value: 2, count: 2 }, { value: 2, count: 3 }, { value: 7, count: 1 }, { value: 2, count: 1 },
], 7) {
    Ok([{ value: 2, count: 5 }, { value: 7, count: 1 }, { value: 2, count: 1 }]) => Bool.True
    _ => Bool.False
}

expect match (
    Rle.normalize([], 0),
    Rle.normalize([{ value: 4, count: 0 }], 1),
    Rle.normalize([{ value: 1, count: 32768 }, { value: 1, count: 32768 }], 100000),
    Rle.normalize([{ value: 1, count: 65536 }, { value: 1, count: 1 }], 100000),
    Rle.normalize([{ value: 1, count: 2 }, { value: 1, count: 2 }], 3),
) {
    (Ok([]), Err(Rle.Failure.EmptyRun), Ok([{ value: 1, count: 65536 }]),
     Err(Rle.Failure.OverByteBudget), Err(Rle.Failure.OverByteBudget)) => Bool.True
    _ => Bool.False
}

window_fixture : List(Rle.Run)
window_fixture = [{ value: 1, count: 3 }, { value: 2, count: 2 }, { value: 3, count: 4 }]

expect match (
    Rle.decode_window(window_fixture, 2, 4, 9),
    Rle.decode_window(window_fixture, 3, 2, 9),
    Rle.decode_window(window_fixture, 9, 0, 9),
    Rle.decode_window([], 0, 0, 0),
    Rle.decode_window(window_fixture, 8, 1, 9),
) {
    (Ok([1, 2, 2, 3]), Ok([2, 2]), Ok([]), Ok([]), Ok([3])) => Bool.True
    _ => Bool.False
}

expect match (
    Rle.decode_window(window_fixture, 10, 0, 9),
    Rle.decode_window(window_fixture, 1, 18446744073709551615, 9),
    Rle.decode_window(window_fixture, 0, 1, 8),
    Rle.decode_window(List.append(window_fixture, { value: 4, count: 0 }), 0, 1, 10),
) {
    (Err(Rle.WindowFailure.Outside), Err(Rle.WindowFailure.Outside),
     Err(Rle.WindowFailure.Malformed(Rle.Failure.OverByteBudget)),
     Err(Rle.WindowFailure.Malformed(Rle.Failure.EmptyRun))) => Bool.True
    _ => Bool.False
}

expect List.all(List.map_with_index(List.repeat(Bool.True, 10), |_, index| index), |offset|
    List.all(List.map_with_index(List.repeat(Bool.True, 10 - offset), |_, index| index), |length|
        match (Rle.decode_window(window_fixture, offset, length, 9), Rle.decode(window_fixture, 9)) {
            (Ok(window_bytes), Ok(expanded)) => window_bytes == List.take_first(List.drop_first(expanded, offset), length)
            _ => Bool.False
        }
    )
)

expect {
    source = [{ value: 1, count: 3 }, { value: 1, count: 2 }, { value: 2, count: 3 }]
    match (
        Rle.slice_runs(source, 2, 5, 8),
        Rle.slice_runs(source, 8, 0, 8),
        Rle.slice_runs(source, 8, 1, 8),
        Rle.slice_runs(List.append(source, { value: 4, count: 0 }), 0, 1, 9),
    ) {
        (Ok([{ value: 1, count: 3 }, { value: 2, count: 2 }]), Ok([]), Err(Rle.WindowFailure.Outside),
            Err(Rle.WindowFailure.Malformed(Rle.Failure.EmptyRun))) => Bool.True
        _ => Bool.False
    }
}

expect List.all(List.map_with_index(List.repeat(Bool.True, 10), |_, index| index), |offset|
    List.all(List.map_with_index(List.repeat(Bool.True, 10 - offset), |_, index| index), |length|
        match (Rle.slice_runs(window_fixture, offset, length, 9), Rle.decode_window(window_fixture, offset, length, 9)) {
            (Ok(clipped), Ok(bytes)) => match Rle.decode(clipped, length) {
                Ok(decoded) => decoded == bytes
                Err(_) => Bool.False
            }
            _ => Bool.False
        }
    )
)

# At the expanded-byte cap, adjacent same-value runs still collapse across
# a clipped boundary, and a tiny window cannot bypass the source budget.
expect {
    at_cap = [{ value: 6, count: 32768 }, { value: 6, count: 32768 }]
    match (
        Rle.slice_runs(at_cap, 32767, 2, 65536),
        Rle.slice_runs(at_cap, 65535, 1, 65536),
        Rle.slice_runs(at_cap, 65536, 0, 65536),
        Rle.slice_runs(at_cap, 65536, 1, 65536),
        Rle.slice_runs(at_cap, 0, 1, 65535),
    ) {
        (Ok([{ value: 6, count: 2 }]), Ok([{ value: 6, count: 1 }]), Ok([]),
            Err(Rle.WindowFailure.Outside), Err(Rle.WindowFailure.Malformed(Rle.Failure.OverByteBudget))) => Bool.True
        _ => Bool.False
    }
}

expect match (
    Rle.byte_at(window_fixture, 0, 9),
    Rle.byte_at(window_fixture, 3, 9),
    Rle.byte_at(window_fixture, 8, 9),
    Rle.byte_at(window_fixture, 9, 9),
    Rle.byte_at([], 0, 0),
    Rle.byte_at(List.append(window_fixture, { value: 4, count: 0 }), 0, 10),
    Rle.byte_at(window_fixture, 0, 8),
) {
    (Ok(1), Ok(2), Ok(3), Err(Rle.WindowFailure.Outside), Err(Rle.WindowFailure.Outside),
        Err(Rle.WindowFailure.Malformed(Rle.Failure.EmptyRun)),
        Err(Rle.WindowFailure.Malformed(Rle.Failure.OverByteBudget))) => Bool.True
    _ => Bool.False
}

expect List.all(List.map_with_index(List.repeat(Bool.True, 9), |_, index| index), |offset|
    match (Rle.byte_at(window_fixture, offset, 9), Rle.decode_window(window_fixture, offset, 1, 9)) {
        (Ok(first), Ok([second])) => first == second
        _ => Bool.False
    }
)

## Summaries count adjacent runs, not distinct byte values, without decoding.
expect {
    split_runs : List(Rle.Run)
    split_runs = [{ value: 7, count: 2 }, { value: 7, count: 1 },
        { value: 9, count: 2 }, { value: 7, count: 1 }]
    match (Rle.summarize(split_runs, 6), Rle.normalize(split_runs, 6),
        Rle.summarize([], 0), Rle.summarize(split_runs, 5),
        Rle.summarize(List.append(split_runs, { value: 3, count: 0 }), 6)) {
        (Ok(summary), Ok(canonical), Ok(empty), Err(Rle.Failure.OverByteBudget), Err(Rle.Failure.EmptyRun)) =>
            summary.expanded_bytes == 6 and summary.input_runs == 4
            and summary.canonical_runs == 3 and summary.canonical_runs == List.len(canonical)
            and empty.expanded_bytes == 0 and empty.input_runs == 0 and empty.canonical_runs == 0
        _ => Bool.False
    }
}

# Bytes are read after the prefix and a single mutation invalidates the checksum.
expect ByteHeader.decode_u16_be([0, 1, 2], 1) == Ok(258)
expect Checksum.verify_fletcher16([1, 2, 3], 2566) and !Checksum.verify_fletcher16([1, 2, 4], 2566)
