# ABI scope: pure Roc varint codec module (`Varint`) in `pkgs/id/packages/id-codec`.
# Operates strictly on in-memory `List(U8)` buffers; outside the Wasm32 guest FFI
# boundaries in `../../examples/roc-world/ABI.md` (Plaza ABI v1),
# `../../examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1), and
# `../../examples/roc-stdio/platform.roc`; defines no direct FFI or host shims.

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

    ## Prefix a UTF-8 string with its canonical varint byte length.
    encode_str_framed : Str -> List(U8)
    encode_str_framed = |text| encode_bytes_framed(Str.to_utf8(text))

    ## Decode one length-delimited UTF-8 string starting at `offset`.
    decode_str_framed_at : List(U8), U64 -> Try({ text : Str, consumed : U64 }, [Frame(Failure), BadUtf8])
    decode_str_framed_at = |buffer, offset| match decode_bytes_framed_at(buffer, offset) {
        Err(reason) => Err(Frame(reason))
        Ok(frame) => match Str.from_utf8(frame.bytes) {
            Ok(text) => Ok({ text, consumed: frame.consumed })
            Err(_) => Err(BadUtf8)
        }
    }

    ## Decode one length-delimited UTF-8 string from the start of `buffer`.
    decode_str_framed : List(U8) -> Try({ text : Str, consumed : U64 }, [Frame(Failure), BadUtf8])
    decode_str_framed = |buffer| decode_str_framed_at(buffer, 0)

    ## Count canonical varints in a contiguous buffer without allocating a decoded list.
    count_list : List(U8) -> Try(U64, Failure)
    count_list = |bytes| count_list_next(bytes, 0, 0)


    ## Map a signed 64-bit integer to its canonical ZigZag unsigned representation.
    zigzag_encode : I64 -> U64
    zigzag_encode = |value| {
        if value < 0 { I64.to_u64_wrap(-(value + 1)) * 2 + 1 }
        else { I64.to_u64_wrap(value) * 2 }
    }

    ## Recover a signed 64-bit integer from its ZigZag unsigned representation.
    zigzag_decode : U64 -> I64
    zigzag_decode = |encoded| {
        half = U64.to_i64_wrap(encoded / 2)
        if encoded % 2 == 0 { half } else { -half - 1 }
    }

    ## Exact encoded byte length of `encode_bytes_framed(payload)` without allocating.
    encoded_bytes_framed_len : List(U8) -> U64
    encoded_bytes_framed_len = |payload| {
        len = List.len(payload)
        encoded_len(len) + len
    }

    ## Exact encoded byte length of `encode_str_framed(text)` without allocating a framed buffer.
    encoded_str_framed_len : Str -> U64
    encoded_str_framed_len = |text| {
        len = List.len(Str.to_utf8(text))
        encoded_len(len) + len
    }

    ## True when `bytes` decodes cleanly as a contiguous buffer of canonical unsigned varints.
    is_valid_list : List(U8) -> Bool
    is_valid_list = |bytes| match count_list(bytes) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Advance past one canonical varint starting at `offset`, returning the next byte offset.
    skip_prefix_at : List(U8), U64 -> Try(U64, Failure)
    skip_prefix_at = |bytes, offset| match decode_prefix_at(bytes, offset) {
        Err(reason) => Err(reason)
        Ok(item) => Ok(offset + item.consumed)
    }

    ## Decode one standalone length-delimited byte frame, rejecting trailing bytes.
    decode_bytes_framed_exact : List(U8) -> Try(List(U8), ExactFailure)
    decode_bytes_framed_exact = |buffer| match decode_bytes_framed(buffer) {
        Err(reason) => Err(ExactFailure.Prefix(reason))
        Ok(frame) => if frame.consumed == List.len(buffer) { Ok(frame.bytes) }
            else { Err(ExactFailure.TrailingBytes) }
    }

    ## Decode one standalone length-delimited UTF-8 string frame, rejecting trailing bytes.
    decode_str_framed_exact : List(U8) -> Try(Str, [Frame(ExactFailure), BadUtf8])
    decode_str_framed_exact = |buffer| match decode_bytes_framed_exact(buffer) {
        Err(reason) => Err(Frame(reason))
        Ok(bytes) => match Str.from_utf8(bytes) {
            Ok(text) => Ok(text)
            Err(_) => Err(BadUtf8)
        }
    }

    ## True when `bytes` encodes exactly one canonical unsigned varint with no trailing bytes.
    is_canonical_exact : List(U8) -> Bool
    is_canonical_exact = |bytes| match decode_exact(bytes) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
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

count_list_next : List(U8), U64, U64 -> Try(U64, Varint.Failure)
count_list_next = |bytes, offset, count| {
    if offset >= List.len(bytes) {
        Ok(count)
    } else {
        match decode_next_at(bytes, offset, 0, 0) {
            Err(reason) => Err(reason)
            Ok(item) => count_list_next(bytes, offset + item.consumed, count + 1)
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
expect {
    f1 = Varint.encode_str_framed("hello")
    f2 = Varint.encode_str_framed("")
    combined = List.concat(f1, f2)
    first_ok = match Varint.decode_str_framed(combined) {
        Ok(item) => item.text == "hello" and item.consumed == 6
        Err(_) => Bool.False
    }
    second_ok = match Varint.decode_str_framed_at(combined, 6) {
        Ok(item) => item.text == "" and item.consumed == 1
        Err(_) => Bool.False
    }
    bad_utf8 = match Varint.decode_str_framed([1, 255]) {
        Err(BadUtf8) => Bool.True
        _ => Bool.False
    }
    truncated = match Varint.decode_str_framed([3, 65]) {
        Err(Frame(Varint.Failure.Truncated)) => Bool.True
        _ => Bool.False
    }
    first_ok and second_ok and bad_utf8 and truncated
}
expect match Varint.count_list([]) {
    Ok(count) => count == 0
    Err(_) => Bool.False
}
expect match Varint.count_list(Varint.encode_list([0, 300, 16384])) {
    Ok(count) => count == 3
    Err(_) => Bool.False
}
expect (match Varint.count_list([128]) { Err(Varint.Failure.Truncated) => Bool.True, _ => Bool.False })
expect Varint.zigzag_encode(0) == 0
expect Varint.zigzag_encode(-1) == 1
expect Varint.zigzag_encode(1) == 2
expect Varint.zigzag_encode(-2) == 3
expect Varint.zigzag_decode(Varint.zigzag_encode(9223372036854775807)) == 9223372036854775807
expect Varint.zigzag_decode(Varint.zigzag_encode(-9223372036854775808)) == -9223372036854775808
expect Varint.encoded_bytes_framed_len([10, 20, 30]) == List.len(Varint.encode_bytes_framed([10, 20, 30]))
expect Varint.encoded_bytes_framed_len([]) == 1
expect Varint.encoded_str_framed_len("hello") == List.len(Varint.encode_str_framed("hello"))
expect Varint.encoded_str_framed_len("") == 1
expect Varint.is_valid_list([])
expect Varint.is_valid_list(Varint.encode_list([0, 300, 16384]))
expect !Varint.is_valid_list([128])
expect !Varint.is_valid_list([128, 0])
expect (match Varint.skip_prefix_at(Varint.encode_list([0, 300, 16384]), 1) { Ok(n) => n == 3, _ => Bool.False })
expect (match Varint.skip_prefix_at([1], 1) { Err(Varint.Failure.Truncated) => Bool.True, _ => Bool.False })
expect (match Varint.decode_bytes_framed_exact(Varint.encode_bytes_framed([10, 20])) { Ok(bytes) => bytes == [10, 20], _ => Bool.False })
expect (match Varint.decode_bytes_framed_exact([1, 10, 99]) { Err(Varint.ExactFailure.TrailingBytes) => Bool.True, _ => Bool.False })
expect (match Varint.decode_str_framed_exact(Varint.encode_str_framed("roc")) { Ok(text) => text == "roc", _ => Bool.False })
expect (match Varint.decode_str_framed_exact([1, 65, 66]) { Err(Frame(Varint.ExactFailure.TrailingBytes)) => Bool.True, _ => Bool.False })
expect (match Varint.decode_str_framed_exact([1, 255]) { Err(BadUtf8) => Bool.True, _ => Bool.False })
expect Varint.is_canonical_exact(Varint.encode(300))
expect !Varint.is_canonical_exact([128, 0])
expect !Varint.is_canonical_exact([1, 2])
