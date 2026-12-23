## One replacement span over two bounded UTF-8 strings.
EditSpan := {}.{
    Span := { start : U64, old_end : U64, new_end : U64 }.{}
    Failure := [TooManyBytes].{}

    ## Exclusive byte end of the longest whole-scalar prefix within budget.
    ## Combines no graphemes and does not modify the source text.
    prefix_boundary : Str, U64 -> Try(U64, Failure)
    prefix_boundary = |text, budget| {
        bytes = Str.to_utf8(text)
        length = List.len(bytes)
        if length > 4096 { Err(Failure.TooManyBytes) }
        else {
            stop = if budget < length { budget } else { length }
            Ok(front_boundary(bytes, bytes, stop))
        }
    }

    ## Inclusive byte start of the longest whole-scalar suffix within budget.
    ## Returns the full input length for an empty suffix.
    suffix_boundary : Str, U64 -> Try(U64, Failure)
    suffix_boundary = |text, budget| {
        bytes = Str.to_utf8(text)
        length = List.len(bytes)
        if length > 4096 { Err(Failure.TooManyBytes) }
        else {
            start = if budget < length { length - budget } else { 0 }
            Ok(advance_boundary(bytes, start))
        }
    }

    ByteRange := { start : U64, stop : U64 }.{}
    Window := [Empty, Bytes(ByteRange)].{}
    WindowFailure := [TooManyBytes, InvalidRange].{}

    ## Largest whole-scalar slice inside a half-open byte range.
    ## Never expands outside the requested range. Does not combine graphemes.
    contained_window : Str, U64, U64 -> Try(Window, WindowFailure)
    contained_window = |text, lo, hi| {
        bytes = Str.to_utf8(text)
        length = List.len(bytes)
        if length > 4096 { Err(WindowFailure.TooManyBytes) }
        else if lo > hi or hi > length { Err(WindowFailure.InvalidRange) }
        else {
            start = advance_boundary(bytes, lo)
            stop = front_boundary(bytes, bytes, hi)
            if start < stop { Ok(Window.Bytes({ start, stop })) } else { Ok(Window.Empty) }
        }
    }

    ## All offsets are UTF-8 scalar boundaries. End offsets are exclusive.
    ## This is not a shortest edit script or a grapheme-aware diff.
    between : Str, Str -> Try(Span, Failure)
    between = |old, new| {
        a = Str.to_utf8(old)
        b = Str.to_utf8(new)
        na = List.len(a)
        nb = List.len(b)
        if na > 4096 or nb > 4096 { Err(Failure.TooManyBytes) }
        else {
            limit = if na < nb { na } else { nb }
            raw_start = common_front(a, b, 0, limit)
            first = front_boundary(a, b, raw_start)
            raw_tail = common_back(a, b, na, nb, first, 0)
            tail = tail_boundary(a, b, na, nb, raw_tail)
            Ok({ start: first, old_end: na - tail, new_end: nb - tail })
        }
    }
    ReplaceFailure := [TooManyBytes, InvalidRange, SplitScalar].{}

    ## Replace one half-open UTF-8 range, or insert at an empty range.
    ## Both endpoints must already be scalar boundaries; no rounding.
    replace_range : Str, U64, U64, Str -> Try(Str, ReplaceFailure)
    replace_range = |original, lo, hi, replacement| {
        original_bytes = Str.to_utf8(original)
        replacement_bytes = Str.to_utf8(replacement)
        size = List.len(original_bytes)
        replacement_size = List.len(replacement_bytes)
        if replacement_size > 4096 { Err(ReplaceFailure.TooManyBytes) }
        else { match checked_range(original_bytes, lo, hi) {
            Err(reason) => Err(reason)
            Ok(_) => if size - (hi - lo) + replacement_size > 4096 { Err(ReplaceFailure.TooManyBytes) }
                else {
                    prefix = List.take_first(original_bytes, lo)
                    suffix = List.drop_first(original_bytes, hi)
                    # All three portions are complete valid UTF-8 scalar sequences.
                    Ok(Str.from_utf8_lossy(List.concat(List.concat(prefix, replacement_bytes), suffix)))
                }
        } }
    }

    ## Read a half-open slice without rounding either endpoint.
    slice_exact : Str, U64, U64 -> Try(Str, ReplaceFailure)
    slice_exact = |text, lo, hi| {
        bytes = Str.to_utf8(text)
        match checked_range(bytes, lo, hi) {
            Err(reason) => Err(reason)
            Ok(_) => Ok(Str.from_utf8_lossy(List.take_first(List.drop_first(bytes, lo), hi - lo)))
        }
    }


    ## Translate a scalar-aligned UTF-8 byte offset into UTF-16 code units.
    byte_to_utf16 : Str, U64 -> Try(U64, ReplaceFailure)
    byte_to_utf16 = |text, offset| {
        bytes = Str.to_utf8(text)
        match checked_range(bytes, offset, offset) {
            Err(reason) => Err(reason)
            Ok(_) => Ok(List.fold(List.take_first(bytes, offset), 0.U64, |units, byte|
                if byte >= 240 { units + 2 }
                else if byte < 128 or byte >= 192 { units + 1 }
                else { units }))
        }
    }

    ## Convert a browser UTF-16 position to bytes without splitting a surrogate pair.
    utf16_to_byte : Str, U64 -> Try(U64, ReplaceFailure)
    utf16_to_byte = |text, offset| {
        if Str.count_utf8_bytes(text) > 4096 { Err(ReplaceFailure.TooManyBytes) }
        else { seek_utf16(Str.to_utf8(text), 0, offset) }
    }


    ## Translate both endpoints of a half-open browser selection in one scan.
    ## Reject reversed ranges and selections inside surrogate pairs.
    utf16_range_to_bytes : Str, U64, U64 -> Try(ByteRange, ReplaceFailure)
    utf16_range_to_bytes = |text, lo, hi| {
        if Str.count_utf8_bytes(text) > 4096 { Err(ReplaceFailure.TooManyBytes) }
        else if lo > hi { Err(ReplaceFailure.InvalidRange) }
        else {
            bytes = Str.to_utf8(text)
            match seek_utf16(bytes, 0, lo) {
                Err(reason) => Err(reason)
                Ok(start) => match seek_utf16(bytes, start, hi - lo) {
                    Err(reason) => Err(reason)
                    Ok(stop) => Ok({ start, stop })
                }
            }
        }
    }

}

seek_utf16 : List(U8), U64, U64 -> Try(U64, EditSpan.ReplaceFailure)
seek_utf16 = |bytes, cursor_byte, left| {
    if left == 0 { Ok(cursor_byte) }
    else match List.get(bytes, cursor_byte) {
        Err(_) => Err(EditSpan.ReplaceFailure.InvalidRange)
        Ok(byte) => {
            width = if byte < 128 { 1 } else if byte < 224 { 2 } else if byte < 240 { 3 } else { 4 }
            units = if width == 4 { 2 } else { 1 }
            if left < units { Err(EditSpan.ReplaceFailure.SplitScalar) }
            else { seek_utf16(bytes, cursor_byte + width, left - units) }
        }
    }
}

checked_range : List(U8), U64, U64 -> Try({}, EditSpan.ReplaceFailure)
checked_range = |bytes, lo, hi| {
    size = List.len(bytes)
    if size > 4096 { Err(EditSpan.ReplaceFailure.TooManyBytes) }
    else if lo > hi or hi > size { Err(EditSpan.ReplaceFailure.InvalidRange) }
    else if is_continuation(bytes, lo) or is_continuation(bytes, hi) { Err(EditSpan.ReplaceFailure.SplitScalar) }
    else { Ok({}) }
}

is_continuation : List(U8), U64 -> Bool
is_continuation = |bytes, i| {
    b = List.get(bytes, i) ?? 0
    b >= 128 and b < 192
}

advance_boundary : List(U8), U64 -> U64
advance_boundary = |bytes, at| {
    if is_continuation(bytes, at) { advance_boundary(bytes, at + 1) }
    else { at }
}

common_front : List(U8), List(U8), U64, U64 -> U64
common_front = |a, b, at, limit| {
    if at >= limit { at }
    else if List.get(a, at) == List.get(b, at) { common_front(a, b, at + 1, limit) }
    else { at }
}

front_boundary : List(U8), List(U8), U64 -> U64
front_boundary = |a, b, at| {
    if at > 0 and (is_continuation(a, at) or is_continuation(b, at)) { front_boundary(a, b, at - 1) }
    else { at }
}

common_back : List(U8), List(U8), U64, U64, U64, U64 -> U64
common_back = |a, b, ea, eb, first, count| {
    if ea <= first or eb <= first { count }
    else if List.get(a, ea - 1) == List.get(b, eb - 1) { common_back(a, b, ea - 1, eb - 1, first, count + 1) }
    else { count }
}

tail_boundary : List(U8), List(U8), U64, U64, U64 -> U64
tail_boundary = |a, b, na, nb, tail| {
    if tail > 0 and (is_continuation(a, na - tail) or is_continuation(b, nb - tail)) {
        tail_boundary(a, b, na, nb, tail - 1)
    } else { tail }
}
