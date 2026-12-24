## Canonical unsigned base-128 integers for bounded in-memory byte buffers.
Varint := {}.{
    Decoded := { value : U64, consumed : U64 }.{}
    SignedDecoded := { value : I64, consumed : U64 }.{}
    Failure := [Truncated, Overflow, NonCanonical].{}
    ExactFailure := [Prefix(Failure), TrailingBytes].{}

    ## Maximum canonical byte length for a 64-bit base-128 varint.
    max_bytes : U64
    max_bytes = 10

    ## Exact encoded byte length (1..10) for an unsigned value without allocating.
    encoded_len : U64 -> U64
    encoded_len = |value| encoded_len_next(value, 1)

    ## Exact encoded byte length (1..10) for a ZigZag signed value without allocating.
    encoded_signed_len : I64 -> U64
    encoded_signed_len = |value| {
        encoded = if value < 0 { I64.to_u64_wrap(-(value + 1)) * 2 + 1 }
            else { I64.to_u64_wrap(value) * 2 }
        encoded_len(encoded)
    }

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

    ## Encode a sequence of unsigned integers into one contiguous byte buffer.
    encode_list : List(U64) -> List(U8)
    encode_list = |values| List.fold(values, [], |out, value| encode_next(value, out))

    ## Decode a contiguous buffer of canonical unsigned varints until exhaustion.
    decode_list : List(U8) -> Try(List(U64), Failure)
    decode_list = |bytes| decode_list_next(bytes, 0, [])

    ## Encode a sequence of ZigZag signed integers into one contiguous byte buffer.
    encode_signed_list : List(I64) -> List(U8)
    encode_signed_list = |values| List.fold(values, [], |out, value| {
        encoded = if value < 0 { I64.to_u64_wrap(-(value + 1)) * 2 + 1 }
            else { I64.to_u64_wrap(value) * 2 }
        encode_next(encoded, out)
    })

    ## Decode a contiguous buffer of canonical ZigZag signed varints until exhaustion.
    decode_signed_list : List(U8) -> Try(List(I64), Failure)
    decode_signed_list = |bytes| decode_signed_list_next(bytes, 0, [])

    ## Read one unsigned varint starting at byte `offset` without slicing `bytes`.
    decode_prefix_at : List(U8), U64 -> Try(Decoded, Failure)
    decode_prefix_at = |bytes, offset| {
        if offset >= List.len(bytes) {
            Err(Failure.Truncated)
        } else {
            decode_next_at(bytes, offset, 0, 0)
        }
    }

    ## Read one ZigZag signed varint starting at byte `offset` without slicing `bytes`.
    decode_signed_prefix_at : List(U8), U64 -> Try(SignedDecoded, Failure)
    decode_signed_prefix_at = |bytes, offset| match decode_prefix_at(bytes, offset) {
        Err(reason) => Err(reason)
        Ok(item) => {
            half = U64.to_i64_wrap(item.value / 2)
            value = if item.value % 2 == 0 { half } else { -half - 1 }
            Ok({ value, consumed: item.consumed })
        }
    }

    ## Total canonical byte length of an encoded unsigned list without allocating.
    encoded_list_len : List(U64) -> U64
    encoded_list_len = |values| List.fold(values, 0.U64, |total, value| total + encoded_len(value))

    ## Total canonical byte length of an encoded ZigZag signed list without allocating.
    encoded_signed_list_len : List(I64) -> U64
    encoded_signed_list_len = |values| List.fold(values, 0.U64, |total, value| total + encoded_signed_len(value))

    ## Prefix a byte payload with its canonical varint byte length.
    encode_bytes_framed : List(U8) -> List(U8)
    encode_bytes_framed = |payload| List.concat(encode(List.len(payload)), payload)

    ## Decode one length-delimited byte frame starting at `offset` without slicing the prefix.
    decode_bytes_framed_at : List(U8), U64 -> Try({ bytes : List(U8), consumed : U64 }, Failure)
    decode_bytes_framed_at = |buffer, offset| match decode_prefix_at(buffer, offset) {
        Err(reason) => Err(reason)
        Ok(header) => {
            payload_start = offset + header.consumed
            remaining = List.len(buffer) - payload_start
            if header.value > remaining {
                Err(Failure.Truncated)
            } else {
                payload = List.take_first(List.drop_first(buffer, payload_start), header.value)
                Ok({ bytes: payload, consumed: header.consumed + header.value })
            }
        }
    }

    ## Decode one length-delimited byte frame from the start of `buffer`.
    decode_bytes_framed : List(U8) -> Try({ bytes : List(U8), consumed : U64 }, Failure)
    decode_bytes_framed = |buffer| decode_bytes_framed_at(buffer, 0)

}

encoded_len_next : U64, U64 -> U64
encoded_len_next = |value, count|
    if value < 128 { count } else { encoded_len_next(value / 128, count + 1) }

encode_next : U64, List(U8) -> List(U8)
encode_next = |value, out| {
    low = U64.to_u8_wrap(value % 128)
    if value < 128 { List.append(out, low) }
    else { encode_next(value / 128, List.append(out, 128 + low)) }
}

decode_next : List(U8), U64, U64 -> Try(Varint.Decoded, Varint.Failure)
decode_next = |bytes, index, prior| decode_next_at(bytes, 0, index, prior)

decode_next_at : List(U8), U64, U64, U64 -> Try(Varint.Decoded, Varint.Failure)
decode_next_at = |bytes, offset, index, prior| match List.get(bytes, offset + index) {
    Err(_) => Err(Varint.Failure.Truncated)
    Ok(byte) => {
        more = byte >= 128
        low = U8.to_u64(byte % 128)
        if index == 9 and (more or low > 1) { Err(Varint.Failure.Overflow) }
        else {
            value = prior + U64.shl_wrap(low, U64.to_u8_wrap(index * 7))
            if more { decode_next_at(bytes, offset, index + 1, value) }
            else if index > 0 and low == 0 { Err(Varint.Failure.NonCanonical) }
            else { Ok({ value, consumed: index + 1 }) }
        }
    }
}

decode_list_next : List(U8), U64, List(U64) -> Try(List(U64), Varint.Failure)
decode_list_next = |bytes, offset, out| {
    if offset >= List.len(bytes) {
        Ok(out)
    } else {
        match decode_next_at(bytes, offset, 0, 0) {
            Err(reason) => Err(reason)
            Ok(item) => decode_list_next(bytes, offset + item.consumed, List.append(out, item.value))
        }
    }
}

decode_signed_list_next : List(U8), U64, List(I64) -> Try(List(I64), Varint.Failure)
decode_signed_list_next = |bytes, offset, out| {
    if offset >= List.len(bytes) {
        Ok(out)
    } else {
        match decode_next_at(bytes, offset, 0, 0) {
            Err(reason) => Err(reason)
            Ok(item) => {
                half = U64.to_i64_wrap(item.value / 2)
                value = if item.value % 2 == 0 { half } else { -half - 1 }
                decode_signed_list_next(bytes, offset + item.consumed, List.append(out, value))
            }
        }
    }
}

expect match Varint.decode_prefix_at(Varint.encode_list([0, 300, 16384]), 1) {
    Ok(item) => item.value == 300 and item.consumed == 2
    Err(_) => Bool.False
}
expect match Varint.decode_signed_prefix_at(Varint.encode_signed_list([0, -1, 42]), 1) {
    Ok(item) => item.value == -1 and item.consumed == 1
    Err(_) => Bool.False
}
expect (match Varint.decode_prefix_at([1], 1) { Err(Varint.Failure.Truncated) => Bool.True, _ => Bool.False })
expect (match Varint.decode_signed_prefix_at([], 0) { Err(Varint.Failure.Truncated) => Bool.True, _ => Bool.False })

expect Varint.encoded_list_len([0, 300, 16384]) == List.len(Varint.encode_list([0, 300, 16384]))
expect Varint.encoded_signed_list_len([0, -1, 42, -1000]) == List.len(Varint.encode_signed_list([0, -1, 42, -1000]))
expect {
    f1 = Varint.encode_bytes_framed([10, 20, 30])
    f2 = Varint.encode_bytes_framed([])
    combined = List.concat(f1, f2)
    first_ok = match Varint.decode_bytes_framed(combined) {
        Ok(item) => item.bytes == [10, 20, 30] and item.consumed == 4
        Err(_) => Bool.False
    }
    second_ok = match Varint.decode_bytes_framed_at(combined, 4) {
        Ok(item) => item.bytes == [] and item.consumed == 1
        Err(_) => Bool.False
    }
    short_err = match Varint.decode_bytes_framed([4, 10, 20]) {
        Err(Varint.Failure.Truncated) => Bool.True
        _ => Bool.False
    }
    first_ok and second_ok and short_err
}
