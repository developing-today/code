import codec.Varint

VarintConsumer := {}.{}

expect Varint.encode(0) == [0] and Varint.encode(127) == [127] and Varint.encode(128) == [128, 1]
    and Varint.encode(624485) == [229, 142, 38]
    and Varint.encode(18446744073709551615) == List.append(List.repeat(255, 9), 1)

expect {
    values = [0, 1, 127, 128, 129, 16383, 16384, 624485, 2147483648, 4294967296, 9223372036854775808, 18446744073709551615]
    List.all(values, |value| {
        bytes = Varint.encode(value)
        match Varint.decode_prefix(List.concat(bytes, [150, 1, 9])) {
            Ok(decoded) => decoded.value == value and decoded.consumed == List.len(bytes)
            _ => Bool.False
        }
    })
}

expect match (
    Varint.decode_prefix([]),
    Varint.decode_prefix(List.repeat(128, 9)),
    Varint.decode_prefix([128, 0]),
    Varint.decode_prefix([129, 128, 0]),
    Varint.decode_prefix(List.append(List.repeat(255, 9), 2)),
    Varint.decode_prefix(List.repeat(128, 11)),
) {
    (Err(Varint.Failure.Truncated), Err(Varint.Failure.Truncated),
        Err(Varint.Failure.NonCanonical), Err(Varint.Failure.NonCanonical),
        Err(Varint.Failure.Overflow), Err(Varint.Failure.Overflow)) => Bool.True
    _ => Bool.False
}

signed_prefix_is : List(U8), I64, U64 -> Bool
signed_prefix_is = |bytes, value, consumed| match Varint.decode_signed_prefix(bytes) {
    Ok(item) => item.value == value and item.consumed == consumed
    Err(_) => Bool.False
}

expect Varint.encode_signed(0) == [0] and Varint.encode_signed(-1) == [1] and Varint.encode_signed(1) == [2]
expect Varint.encode_signed(63) == [126] and Varint.encode_signed(-64) == [127]
expect Varint.encode_signed(64) == [128, 1] and Varint.encode_signed(-65) == [129, 1]
expect Varint.encode_signed(-9223372036854775808) == List.append(List.repeat(255, 9), 1)
expect Varint.encode_signed(9223372036854775807) == List.concat([254], List.append(List.repeat(255, 8), 1))
expect {
    values : List(I64)
    values = [-9223372036854775808, -65536, -65, -64, -1, 0, 1, 63, 64, 65536, 9223372036854775807]
    List.all(values, |value| {
        bytes = Varint.encode_signed(value)
        signed_prefix_is(List.append(bytes, 250), value, List.len(bytes))
    })
}
expect signed_prefix_is([1, 128], -1, 1) and signed_prefix_is([129, 1, 255], -65, 2)
expect match (Varint.decode_signed_prefix([]), Varint.decode_signed_prefix([128, 0]),
    Varint.decode_signed_prefix(List.append(List.repeat(255, 9), 2))) {
    (Err(Varint.Failure.Truncated), Err(Varint.Failure.NonCanonical), Err(Varint.Failure.Overflow)) => Bool.True
    _ => Bool.False
}

expect match (
    Varint.decode_exact(Varint.encode(18446744073709551615)),
    Varint.decode_signed_exact(Varint.encode_signed(-9223372036854775808)),
    Varint.decode_signed_exact(Varint.encode_signed(9223372036854775807)),
) {
    (Ok(top), Ok(low), Ok(high)) => top == 18446744073709551615
        and low == -9223372036854775808 and high == 9223372036854775807
    _ => Bool.False
}
expect match (
    Varint.decode_exact([128, 1, 0]),
    Varint.decode_signed_exact([1, 128]),
    Varint.decode_prefix([128, 1, 0]),
) {
    (Err(Varint.ExactFailure.TrailingBytes), Err(Varint.ExactFailure.TrailingBytes), Ok(prefix)) =>
        prefix.value == 128 and prefix.consumed == 2
    _ => Bool.False
}
expect match (
    Varint.decode_exact([]),
    Varint.decode_signed_exact([128, 0, 1]),
    Varint.decode_exact(List.append(List.repeat(255, 9), 2)),
) {
    (Err(Varint.ExactFailure.Prefix(Varint.Failure.Truncated)),
     Err(Varint.ExactFailure.Prefix(Varint.Failure.NonCanonical)),
     Err(Varint.ExactFailure.Prefix(Varint.Failure.Overflow))) => Bool.True
    _ => Bool.False
}

expect Varint.max_bytes == 10
expect {
    values = [0, 1, 127, 128, 16383, 16384, 2097151, 2097152, 4294967296, 18446744073709551615]
    List.all(values, |value| Varint.encoded_len(value) == List.len(Varint.encode(value)))
        and Varint.encoded_len(0) == 1
        and Varint.encoded_len(18446744073709551615) == Varint.max_bytes
}
expect {
    signed_values : List(I64)
    signed_values = [-9223372036854775808, -65536, -65, -64, -1, 0, 1, 63, 64, 65536, 9223372036854775807]
    List.all(signed_values, |value| Varint.encoded_signed_len(value) == List.len(Varint.encode_signed(value)))
        and Varint.encoded_signed_len(-9223372036854775808) == Varint.max_bytes
        and Varint.encoded_signed_len(9223372036854775807) == Varint.max_bytes
}
expect {
    values : List(U64)
    values = [0, 127, 128, 624485, 18446744073709551615]
    bytes = Varint.encode_list(values)
    match (Varint.decode_list([]), Varint.decode_list(bytes)) {
        (Ok(empty), Ok(roundtrip)) => List.len(empty) == 0 and roundtrip == values
        _ => Bool.False
    }
}
expect {
    values : List(I64)
    values = [-9223372036854775808, -65, -1, 0, 1, 64, 9223372036854775807]
    bytes = Varint.encode_signed_list(values)
    match (Varint.decode_signed_list([]), Varint.decode_signed_list(bytes)) {
        (Ok(empty), Ok(roundtrip)) => List.len(empty) == 0 and roundtrip == values
        _ => Bool.False
    }
}
expect match (
    Varint.decode_list([0, 128]),
    Varint.decode_list([1, 128, 0]),
    Varint.decode_signed_list(List.concat([2], List.append(List.repeat(255, 9), 2))),
) {
    (Err(Varint.Failure.Truncated), Err(Varint.Failure.NonCanonical), Err(Varint.Failure.Overflow)) => Bool.True
    _ => Bool.False
}
