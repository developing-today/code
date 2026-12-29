import codec.FrameDelta
import codec.Varint

FrameDeltaVarint0808z := {}.{}

# FrameDelta: reverse_edits and invert rewind an applied frame to its exact base.
expect {
    base = [10.U8, 20, 30, 40, 50, 60]
    next = [10.U8, 99, 30, 44, 50, 1]
    match FrameDelta.between(base, next, 16) {
        Ok(edits) => match (
            FrameDelta.apply(base, edits, 16),
            FrameDelta.reverse_edits(base, edits, 16),
            FrameDelta.invert(base, edits, 16),
        ) {
            (Ok(applied), Ok(rev), Ok(inv)) =>
                applied == next
                    and List.map(rev, |edit| (edit.index, edit.byte)) == List.map(inv, |edit| (edit.index, edit.byte))
                    and FrameDelta.changed_count(edits) == 3
                    and !FrameDelta.is_noop(edits)
                    and FrameDelta.encoded_len(edits) == 14
                    and match (FrameDelta.apply(applied, rev, 16), FrameDelta.apply(applied, inv, 16)) {
                        (Ok(rewound), Ok(restored)) => rewound == base and restored == base
                        _ => Bool.False
                    }
            _ => Bool.False
        }
        Err(_) => Bool.False
    }
}

# FrameDelta: noop edits and measure_between Raw vs Sparse decision boundary.
expect {
    same = [1.U8, 2, 3, 4]
    wide_a = List.repeat(0.U8, 32)
    wide_b = List.map_with_index(wide_a, |byte, index| if index == 7 { 99 } else { byte })
    match (
        FrameDelta.between(same, same, 8),
        FrameDelta.measure_between(same, [9.U8, 8, 7, 6], 8),
        FrameDelta.measure_between(wide_a, wide_b, 64),
    ) {
        (Ok(empty_edits), Ok(small_m), Ok(sparse_m)) =>
            FrameDelta.is_noop(empty_edits)
                and FrameDelta.changed_count(empty_edits) == 0
                and FrameDelta.encoded_len(empty_edits) == 5
                and small_m.changed == 4
                and sparse_m.changed == 1
                and sparse_m.sparse_bytes == 8
                and match (small_m.smaller, sparse_m.smaller) {
                    (FrameDelta.Storage.Raw, FrameDelta.Storage.Sparse) => Bool.True
                    _ => Bool.False
                }
        _ => Bool.False
    }
}

# FrameDelta: invert rejects unsorted/duplicate indices and over-budget inputs.
expect match (
    FrameDelta.invert([1.U8, 2, 3], [{ index: 1, byte: 9 }, { index: 1, byte: 8 }], 4),
    FrameDelta.invert([1.U8, 2, 3], [{ index: 2, byte: 9 }, { index: 0, byte: 8 }], 4),
    FrameDelta.invert([1.U8, 2, 3], [{ index: 0, byte: 9 }], 2),
) {
    (Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.Malformed), Err(FrameDelta.Failure.OverBudget)) => Bool.True
    _ => Bool.False
}

# Varint: unsigned and ZigZag signed list round-trips match precomputed byte lengths.
expect {
    nums = [0.U64, 1, 127, 128, 16383, 16384, 1048575]
    enc = Varint.encode_list(nums)
    signed = [0.I64, -1, 1, -64, 63, -65, 64, -9223372036854775808, 9223372036854775807]
    senc = Varint.encode_signed_list(signed)
    Varint.max_bytes == 10
        and List.len(enc) == Varint.encoded_list_len(nums)
        and List.len(senc) == Varint.encoded_signed_list_len(signed)
        and match (Varint.decode_list(enc), Varint.decode_signed_list(senc)) {
            (Ok(unsigned_values), Ok(signed_values)) => unsigned_values == nums and signed_values == signed
            _ => Bool.False
        }
}

# Varint: offset decoding and length-delimited byte framing handle sequential frames and truncation.
expect {
    f1 = Varint.encode_bytes_framed([10.U8, 20, 30])
    f2 = Varint.encode_bytes_framed([])
    stream = List.concat(f1, f2)
    match Varint.decode_bytes_framed_at(stream, 0) {
        Ok(first) => match Varint.decode_bytes_framed_at(stream, first.consumed) {
            Ok(second) =>
                first.bytes == [10.U8, 20, 30]
                    and first.consumed == 4
                    and second.bytes == []
                    and second.consumed == 1
                    and match (
                        Varint.decode_bytes_framed_at(stream, first.consumed + second.consumed),
                        Varint.decode_bytes_framed_at([5.U8, 1, 2], 0),
                    ) {
                        (Err(Varint.Failure.Truncated), Err(Varint.Failure.Truncated)) => Bool.True
                        _ => Bool.False
                    }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}

# Varint: decode_prefix_at / decode_signed_prefix_at and decode_exact trailing-byte rejection.
expect {
    buf = Varint.encode_signed_list([-42.I64, 300])
    match Varint.decode_signed_prefix_at(buf, 0) {
        Ok(a) => match Varint.decode_signed_prefix_at(buf, a.consumed) {
            Ok(b) =>
                a.value == -42
                    and b.value == 300
                    and match (Varint.decode_signed_exact(buf), Varint.decode_prefix_at(buf, List.len(buf))) {
                        (Err(Varint.ExactFailure.TrailingBytes), Err(Varint.Failure.Truncated)) => Bool.True
                        _ => Bool.False
                    }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
}
