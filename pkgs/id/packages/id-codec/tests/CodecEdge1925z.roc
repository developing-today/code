import codec.FrameDelta
import codec.Rle
import codec.Varint

CodecEdge1925z := {}.{}

# Rle: repeat_byte, canonicalization, indexing, replacement, reversal, and budget guards.
expect match (
    Rle.repeat_byte(7, 0, 64),
    Rle.repeat_byte(7, 5, 64),
    Rle.repeat_byte(7, 65, 64),
) {
    (Ok(empty), Ok(single), Err(Rle.Failure.OverByteBudget)) =>
        List.is_empty(empty) and List.len(single) == 1
    _ => Bool.False
}

expect {
    non_canonical : List(Rle.Run)
    non_canonical = [
        { value: 1, count: 2 },
        { value: 1, count: 3 },
        { value: 9, count: 4 },
        { value: 1, count: 1 },
    ]
    match (
        Rle.is_canonical(non_canonical, 64),
        Rle.count_value(non_canonical, 1, 64),
        Rle.count_value(non_canonical, 9, 64),
        Rle.contains_value(non_canonical, 9, 64),
        Rle.contains_value(non_canonical, 2, 64),
        Rle.all_equal(non_canonical, 1, 64),
        Rle.distinct_count(non_canonical, 64),
        Rle.max_run_len(non_canonical, 64),
        Rle.first_index_of(non_canonical, 9, 64),
        Rle.last_index_of(non_canonical, 1, 64),
        Rle.first_index_of(non_canonical, 42, 64),
    ) {
        (
            Ok(Bool.False),
            Ok(6),
            Ok(4),
            Ok(Bool.True),
            Ok(Bool.False),
            Ok(Bool.False),
            Ok(2),
            Ok(5),
            Ok(Found(5)),
            Ok(Found(9)),
            Ok(Missing),
        ) => Bool.True
        _ => Bool.False
    }
}

expect {
    runs : List(Rle.Run)
    runs = [{ value: 10, count: 2 }, { value: 20, count: 3 }, { value: 10, count: 1 }]
    match (
        Rle.replace_value(runs, 20, 10, 64),
        Rle.reverse(runs, 64),
        Rle.concat([{ value: 5, count: 2 }], [{ value: 5, count: 3 }], 64),
        Rle.decoded_len([{ value: 1, count: 0 }], 64),
    ) {
        (Ok(replaced), Ok(reversed), Ok(joined), Err(Rle.Failure.EmptyRun)) =>
            match (Rle.decode(replaced, 64), Rle.decode(reversed, 64), Rle.decode(joined, 64)) {
                (Ok(a), Ok(b), Ok(c)) =>
                    a == [10, 10, 10, 10, 10, 10]
                        and b == [10, 20, 20, 20, 10, 10]
                        and c == [5, 5, 5, 5, 5]
                _ => Bool.False
            }
        _ => Bool.False
    }
}

# Varint: ZigZag identities, exact length helpers, framed bytes/strings, and trailing-byte rejection.
expect Varint.max_bytes == 10
    and Varint.encoded_len(0) == 1
    and Varint.encoded_len(127) == 1
    and Varint.encoded_len(128) == 2
    and Varint.encoded_len(18_446_744_073_709_551_615) == 10
    and Varint.encoded_signed_len(0) == 1
    and Varint.encoded_signed_len(-64) == 1
    and Varint.encoded_signed_len(-65) == 2

expect {
    samples : List(I64)
    samples = [-9_223_372_036_854_775_808, -1000, -65, -1, 0, 1, 63, 1000, 9_223_372_036_854_775_807]
    List.all(samples, |v| Varint.zigzag_decode(Varint.zigzag_encode(v)) == v)
}

expect {
    framed_str = Varint.encode_str_framed("roc-core")
    framed_bytes = Varint.encode_bytes_framed([0, 127, 255])
    bad_utf8 = List.concat(Varint.encode(2), [255, 255])
    match (
        Varint.decode_str_framed_exact(framed_str),
        Varint.decode_str_framed_exact(List.append(framed_str, 0)),
        Varint.decode_str_framed_exact(bad_utf8),
        Varint.decode_bytes_framed_exact(framed_bytes),
        Varint.decode_bytes_framed_exact(List.append(framed_bytes, 1)),
    ) {
        (
            Ok("roc-core"),
            Err(Frame(Varint.ExactFailure.TrailingBytes)),
            Err(BadUtf8),
            Ok([0, 127, 255]),
            Err(Varint.ExactFailure.TrailingBytes),
        ) =>
            List.len(framed_str) == Varint.encoded_str_framed_len("roc-core")
                and List.len(framed_bytes) == Varint.encoded_bytes_framed_len([0, 127, 255])
                and Varint.is_canonical_exact(Varint.encode(300))
                and !Varint.is_canonical_exact([128, 0])
                and Varint.is_valid_list(Varint.encode_list([0, 128, 16384]))
        _ => Bool.False
    }
}

# FrameDelta: measurement, invert round-trip, compose collapse, and window extraction.
expect {
    base : List(U8)
    base = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    mid : List(U8)
    mid = [1, 99, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    final_frame : List(U8)
    final_frame = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 77]
    match (
        FrameDelta.measure_between(base, mid, 64),
        FrameDelta.between(base, mid, 64),
        FrameDelta.between(mid, final_frame, 64),
    ) {
        (Ok(m), Ok(e1), Ok(e2)) =>
            FrameDelta.prefers_sparse(m)
                and FrameDelta.bytes_saved(m) == 4
                and m.changed == 1
                and match (
                    FrameDelta.invert(base, e1, 64),
                    FrameDelta.compose(base, e1, e2, 64),
                    FrameDelta.apply_window(base, e1, 0, 4, 64),
                    FrameDelta.apply_window(base, e1, 10, 5, 64),
                ) {
                    (Ok(inv), Ok(composed), Ok(win), Err(FrameDelta.WindowFailure.Outside)) =>
                        match (FrameDelta.apply(mid, inv, 64), FrameDelta.apply(base, composed, 64)) {
                            (Ok(rewound), Ok(collapsed)) =>
                                rewound == base
                                    and collapsed == final_frame
                                    and FrameDelta.changed_count(composed) == 1
                                    and win == [1, 99, 3, 4]
                                    and FrameDelta.envelope_is_noop({ size: 12, edits: [] })
                                    and FrameDelta.envelope_wire_len({ size: 12, edits: e1 }) == 8
                            _ => Bool.False
                        }
                    _ => Bool.False
                }
        _ => Bool.False
    }
}
