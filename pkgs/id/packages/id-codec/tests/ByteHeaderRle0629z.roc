# Strictly additive id-codec ByteHeader and Rle framing/window tests (Refs #5199).
import codec.ByteHeader
import codec.Rle

ByteHeaderRle0629z := {}.{}

# ByteHeader: u16 LE/BE boundaries, non-zero offset decoding, and range/truncation guards.
expect ByteHeader.max_u16 == 65535
    and ByteHeader.max_u32 == 4294967295
    and ByteHeader.encode_u16_le(0) == Ok([0, 0])
    and ByteHeader.encode_u16_be(0) == Ok([0, 0])
    and ByteHeader.encode_u16_le(65535) == Ok([255, 255])
    and ByteHeader.encode_u16_be(65535) == Ok([255, 255])
    and ByteHeader.encode_u16_le(65536) == Err(OutOfRange)
    and ByteHeader.encode_u16_be(65536) == Err(OutOfRange)

expect ByteHeader.decode_u16_le([0x99, 0x34, 0x12], 1) == Ok(0x1234)
    and ByteHeader.decode_u16_be([0x99, 0x12, 0x34], 1) == Ok(0x1234)
    and ByteHeader.decode_u16_le([0x34, 0x12], 1) == Err(Truncated)
    and ByteHeader.decode_u16_be([], 0) == Err(Truncated)

# ByteHeader: u32 LE/BE round-trip at non-zero offsets and upper-bound enforcement.
expect ByteHeader.encode_u32_le(4294967295) == Ok([255, 255, 255, 255])
    and ByteHeader.encode_u32_be(4294967295) == Ok([255, 255, 255, 255])
    and ByteHeader.encode_u32_le(4294967296) == Err(OutOfRange)
    and ByteHeader.encode_u32_be(4294967296) == Err(OutOfRange)
    and ByteHeader.decode_u32_le([0xaa, 4, 3, 2, 1], 1) == Ok(0x01020304)
    and ByteHeader.decode_u32_be([0xaa, 1, 2, 3, 4], 1) == Ok(0x01020304)
    and ByteHeader.decode_u32_le([1, 2, 3], 0) == Err(Truncated)
    and ByteHeader.decode_u32_be([0, 1, 2, 3], 1) == Err(Truncated)

# Rle: encode/decode round-trip, summary counts, and canonical normalization.
expect {
    sample : List(U8)
    sample = [5, 5, 5, 9, 9, 5]
    match Rle.encode(sample, 16) {
        Ok(runs) => match (Rle.decode(runs, 16), Rle.decoded_len(runs, 16)) {
            (Ok(bytes), Ok(6)) =>
                List.map(runs, |r| (r.value, r.count)) == [(5, 3), (9, 2), (5, 1)]
                    and bytes == sample
            _ => Bool.False
        }
        Err(_) => Bool.False
    }
}

expect {
    runs : List(Rle.Run)
    runs = [{ value: 2, count: 2 }, { value: 2, count: 3 }, { value: 7, count: 4 }]
    match (
        Rle.summarize(runs, 16),
        Rle.normalize(runs, 16),
        Rle.decode_window(runs, 3, 4, 16),
        Rle.slice_runs(runs, 3, 4, 16),
    ) {
        (Ok(summary), Ok(canon), Ok(window), Ok(sliced)) =>
            summary.expanded_bytes == 9 and summary.input_runs == 3 and summary.canonical_runs == 2
                and List.map(canon, |r| (r.value, r.count)) == [(2, 5), (7, 4)]
                and window == [2, 2, 7, 7]
                and List.map(sliced, |r| (r.value, r.count)) == [(2, 2), (7, 2)]
        _ => Bool.False
    }
}

# Rle: window bounds and full-stream suffix validation fail closed.
expect match (
    Rle.decode_window([{ value: 2, count: 5 }], 6, 1, 16),
    Rle.decode_window([{ value: 2, count: 5 }], 3, 3, 16),
    Rle.decode_window([{ value: 2, count: 5 }], 5, 0, 16),
    Rle.slice_runs([{ value: 2, count: 5 }, { value: 7, count: 0 }], 0, 2, 16),
) {
    (Err(Rle.WindowFailure.Outside), Err(Rle.WindowFailure.Outside), Ok([]),
        Err(Rle.WindowFailure.Malformed(Rle.Failure.EmptyRun))) => Bool.True
    _ => Bool.False
}
