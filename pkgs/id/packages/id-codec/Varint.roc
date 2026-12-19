## Canonical unsigned base-128 integers for bounded in-memory byte buffers.
Varint := {}.{
    Decoded := { value : U64, consumed : U64 }.{}
    Failure := [Truncated, Overflow, NonCanonical].{}

    ## Seven low bits per byte, least-significant group first.
    encode : U64 -> List(U8)
    encode = |value| encode_next(value, [])

    ## Read one value from the start. Following fields are not read.
    ## At most ten bytes are inspected; longer encodings of a value fail.
    decode_prefix : List(U8) -> Try(Decoded, Failure)
    decode_prefix = |bytes| decode_next(bytes, 0, 0)
}

encode_next : U64, List(U8) -> List(U8)
encode_next = |value, out| {
    low = U64.to_u8_wrap(value % 128)
    if value < 128 { List.append(out, low) }
    else { encode_next(value / 128, List.append(out, 128 + low)) }
}

decode_next : List(U8), U64, U64 -> Try(Varint.Decoded, Varint.Failure)
decode_next = |bytes, index, prior| match List.get(bytes, index) {
    Err(_) => Err(Varint.Failure.Truncated)
    Ok(byte) => {
        more = byte >= 128
        low = U8.to_u64(byte % 128)
        if index == 9 and (more or low > 1) { Err(Varint.Failure.Overflow) }
        else {
            value = prior + U64.shl_wrap(low, U64.to_u8_wrap(index * 7))
            if more { decode_next(bytes, index + 1, value) }
            else if index > 0 and low == 0 { Err(Varint.Failure.NonCanonical) }
            else { Ok({ value, consumed: index + 1 }) }
        }
    }
}
