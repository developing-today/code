use idp_provider::msgpack_conformance::{
    Family, MAX_NANOS, MsgpackError, Timestamp, decode_bytes_header, decode_int, encode_int,
    encode_uint, expect_family,
};

#[test]
fn shortest_int_encodings_are_golden() {
    assert_eq!(encode_int(0), vec![0x00]);
    assert_eq!(encode_int(127), vec![0x7f]);
    assert_eq!(encode_int(128), vec![0xcc, 0x80]);
    assert_eq!(encode_int(256), vec![0xcd, 0x01, 0x00]);
    assert_eq!(encode_int(65_536), vec![0xce, 0x00, 0x01, 0x00, 0x00]);
    assert_eq!(encode_int(-1), vec![0xff]);
    assert_eq!(encode_int(-32), vec![0xe0]);
    assert_eq!(encode_int(-33), vec![0xd0, 0xdf]);
    assert_eq!(encode_int(-129), vec![0xd1, 0xff, 0x7f]);
    assert_eq!(
        encode_uint(u64::MAX),
        vec![0xcf, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
    );
}

#[test]
fn int_round_trips_at_width_boundaries() {
    for value in [
        0i64,
        127,
        128,
        255,
        256,
        65_535,
        65_536,
        -1,
        -32,
        -33,
        -128,
        -129,
        -32_768,
        -32_769,
        i64::from(i32::MIN),
        i64::MIN + 1,
    ] {
        let wire = encode_int(value);
        assert_eq!(decode_int(&wire, true), Ok((value, wire.len())), "{value}");
    }
}

#[test]
fn non_shortest_encodings_are_flagged_strictly() {
    // 42 carried in a uint16 is legal but not shortest.
    let wide = [0xcd, 0x00, 0x2a];
    assert_eq!(decode_int(&wide, false), Ok((42, 3)));
    assert_eq!(
        decode_int(&wide, true),
        Err(MsgpackError::NonShortestEncoding)
    );
    // -1 carried in an int8 is likewise non-shortest.
    let wide_neg = [0xd0, 0xff];
    assert_eq!(
        decode_int(&wide_neg, true),
        Err(MsgpackError::NonShortestEncoding)
    );
    assert_eq!(decode_int(&[0xcc], true), Err(MsgpackError::UnexpectedEof));
    assert_eq!(
        decode_int(&[0xc1], true),
        Err(MsgpackError::UnknownMarker(0xc1))
    );
}

#[test]
fn timestamp_layouts_round_trip() {
    // timestamp 32: whole seconds in u32 range.
    let ts = Timestamp::new(1_700_000_000, 0).unwrap();
    let wire = ts.encode();
    assert_eq!(wire[0], 0xd6);
    assert_eq!(Timestamp::decode_payload(&wire[2..]), Ok(ts));
    // timestamp 64: nanos plus 34-bit seconds.
    let ts = Timestamp::new(1_700_000_000, MAX_NANOS).unwrap();
    let wire = ts.encode();
    assert_eq!(wire[0], 0xd7);
    assert_eq!(Timestamp::decode_payload(&wire[2..]), Ok(ts));
    // timestamp 96: negative seconds need the long form.
    let ts = Timestamp::new(-1, 500_000_000).unwrap();
    let wire = ts.encode();
    assert_eq!(wire[0], 0xc7);
    assert_eq!(Timestamp::decode_payload(&wire[3..]), Ok(ts));
}

#[test]
fn crafted_out_of_range_nanos_are_rejected_not_panicked() {
    assert_eq!(
        Timestamp::new(0, MAX_NANOS + 1),
        Err(MsgpackError::NanosOutOfRange(MAX_NANOS + 1))
    );
    // timestamp 64 payload with every nanos bit set:
    // (2^30 - 1) nanoseconds is not a real instant.
    let packed: u64 = ((u64::from((1u32 << 30) - 1)) << 34) | 42;
    assert_eq!(
        Timestamp::decode_payload(&packed.to_be_bytes()),
        Err(MsgpackError::NanosOutOfRange((1u32 << 30) - 1))
    );
    // timestamp 96 payload with u32::MAX nanoseconds.
    let mut payload = Vec::new();
    payload.extend_from_slice(&u32::MAX.to_be_bytes());
    payload.extend_from_slice(&0i64.to_be_bytes());
    assert_eq!(
        Timestamp::decode_payload(&payload),
        Err(MsgpackError::NanosOutOfRange(u32::MAX))
    );
    assert_eq!(
        Timestamp::decode_payload(&[0u8; 5]),
        Err(MsgpackError::BadTimestampLength(5))
    );
}

#[test]
fn str_and_bin_families_are_distinguished() {
    // fixstr "abc" header, str 8, bin 8.
    assert_eq!(decode_bytes_header(&[0xa3]), Ok((Family::Str, 3, 1)));
    assert_eq!(decode_bytes_header(&[0xd9, 0x03]), Ok((Family::Str, 3, 2)));
    assert_eq!(decode_bytes_header(&[0xc4, 0x03]), Ok((Family::Bin, 3, 2)));
    assert_eq!(
        decode_bytes_header(&[0xc5, 0x01, 0x00]),
        Ok((Family::Bin, 256, 3))
    );
    // A v4 str payload is not silently a v5 bin payload.
    assert_eq!(expect_family(&[0xd9, 0x03], Family::Str), Ok((3, 2)));
    assert_eq!(
        expect_family(&[0xd9, 0x03], Family::Bin),
        Err(MsgpackError::FamilyMismatch)
    );
    assert_eq!(
        expect_family(&[0xc4, 0x03], Family::Str),
        Err(MsgpackError::FamilyMismatch)
    );
}
