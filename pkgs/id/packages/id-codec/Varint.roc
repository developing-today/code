## Canonical unsigned base-128 integers for bounded in-memory byte buffers.
Varint := {}.{
    Decoded := { value : U64, consumed : U64 }.{}
    SignedDecoded := { value : I64, consumed : U64 }.{}
    Failure := [Truncated, Overflow, NonCanonical].{}
    ExactFailure := [Prefix(Failure), TrailingBytes].{}

    ## Seven low bits per byte, least-significant group first.
    encode : U64 -> List(U8)
    encode = |value| encode_next(value, [])

    ## Read one value from the start. Following fields are not read.
    ## At most ten bytes are inspected; longer encodings of a value fail.
    decode_prefix : List(U8) -> Try(Decoded, Failure)
    decode_prefix = |bytes| decode_next(bytes, 0, 0)

    ## Standard ZigZag interleaves small positive and negative magnitudes.
    ## Add one before negating negatives so I64's minimum is representable.
    encode_signed : I64 -> List(U8)
    encode_signed = |value| {
        encoded = if value < 0 { I64.to_u64_wrap(-(value + 1)) * 2 + 1 }
            else { I64.to_u64_wrap(value) * 2 }
        encode(encoded)
    }

    decode_signed_prefix : List(U8) -> Try(SignedDecoded, Failure)
    decode_signed_prefix = |bytes| match decode_prefix(bytes) {
        Err(reason) => Err(reason)
        Ok(item) => {
            half = U64.to_i64_wrap(item.value / 2)
            value = if item.value % 2 == 0 { half } else { -half - 1 }
            Ok({ value, consumed: item.consumed })
        }
    }

    ## Decode one standalone value, not a prefix of a longer buffer.
    decode_exact : List(U8) -> Try(U64, ExactFailure)
    decode_exact = |bytes| match decode_prefix(bytes) {
        Err(reason) => Err(ExactFailure.Prefix(reason))
        Ok(item) => if item.consumed == List.len(bytes) { Ok(item.value) }
            else { Err(ExactFailure.TrailingBytes) }
    }

    ## Signed ZigZag counterpart with the same standalone contract.
    decode_signed_exact : List(U8) -> Try(I64, ExactFailure)
    decode_signed_exact = |bytes| match decode_signed_prefix(bytes) {
        Err(reason) => Err(ExactFailure.Prefix(reason))
        Ok(item) => if item.consumed == List.len(bytes) { Ok(item.value) }
            else { Err(ExactFailure.TrailingBytes) }
    }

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
