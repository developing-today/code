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
