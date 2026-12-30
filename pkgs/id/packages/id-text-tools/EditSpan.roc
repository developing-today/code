## One replacement span over two bounded UTF-8 strings.
EditSpan := {}.{
    Span := { start : U64, old_end : U64, new_end : U64 }.{}
    Failure := [TooManyBytes].{}

    ## Shared UTF-8 byte ceiling enforced across all `EditSpan` operations.
    max_bytes : U64
    max_bytes = 4096

    ## True when a `Span` represents zero change (`old == new`).
    is_empty : Span -> Bool
    is_empty = |span| span.start == span.old_end and span.start == span.new_end

    ## Number of UTF-8 bytes removed from the original string by `span`.
    deleted_bytes : Span -> U64
    deleted_bytes = |span| if span.old_end >= span.start { span.old_end - span.start } else { 0 }

    ## Number of UTF-8 bytes inserted from the updated string by `span`.
    inserted_bytes : Span -> U64
    inserted_bytes = |span| if span.new_end >= span.start { span.new_end - span.start } else { 0 }

    ## Signed byte-length change (`inserted_bytes - deleted_bytes`) for `span`.
    net_byte_delta : Span -> I64
    net_byte_delta = |span| U64.to_i64_wrap(inserted_bytes(span)) - U64.to_i64_wrap(deleted_bytes(span))

    ## Check whether `offset` is a valid UTF-8 scalar boundary within `text`.
    ## Returns `Ok(Bool.False)` for out-of-range offsets or continuation bytes.
    is_boundary : Str, U64 -> Try(Bool, Failure)
    is_boundary = |text, offset| {
        bytes = Str.to_utf8(text)
        length = List.len(bytes)
        if length > max_bytes { Err(Failure.TooManyBytes) }
        else if offset > length { Ok(Bool.False) }
        else { Ok(!is_continuation(bytes, offset)) }
    }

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

    ## Total UTF-16 code unit length of a bounded UTF-8 string (`<= 4096` bytes).
    utf16_len : Str -> Try(U64, Failure)
    utf16_len = |text| {
        bytes = Str.to_utf8(text)
        if List.len(bytes) > max_bytes { Err(Failure.TooManyBytes) }
        else { Ok(count_utf16_units(bytes)) }
    }

    ## Inverse of `utf16_range_to_bytes`: translate a scalar-aligned half-open
    ## UTF-8 byte range `[lo, hi)` into half-open UTF-16 code-unit offsets.
    byte_range_to_utf16 : Str, U64, U64 -> Try(ByteRange, ReplaceFailure)
    byte_range_to_utf16 = |text, lo, hi| {
        bytes = Str.to_utf8(text)
        match checked_range(bytes, lo, hi) {
            Err(reason) => Err(reason)
            Ok(_) => {
                start = count_utf16_units(List.take_first(bytes, lo))
                delta = count_utf16_units(List.take_first(List.drop_first(bytes, lo), hi - lo))
                Ok({ start, stop: start + delta })
            }
        }
    }

    ## Byte length removed from the old string by `span`.
    old_len : Span -> U64
    old_len = |span| if span.old_end >= span.start { span.old_end - span.start } else { 0 }

    ## Byte length inserted from the new string by `span`.
    new_len : Span -> U64
    new_len = |span| if span.new_end >= span.start { span.new_end - span.start } else { 0 }

    ## Translate a byte offset in `old` into the post-edit coordinate space of `new`.
    ## Offsets inside the replaced interior snap to `span.new_end`.
    map_offset : Span, U64 -> U64
    map_offset = |span, offset| {
        if offset <= span.start {
            offset
        } else if offset < span.old_end {
            span.new_end
        } else {
            span.new_end + (offset - span.old_end)
        }
    }

    ## Apply a `Span` produced by `between(old, new)` to reconstruct `new` from `old`.
    apply_span : Str, Span, Str -> Try(Str, ReplaceFailure)
    apply_span = |old, span, new| match slice_exact(new, span.start, span.new_end) {
        Err(reason) => Err(reason)
        Ok(replacement) => replace_range(old, span.start, span.old_end, replacement)
    }

    ## Symmetric undo span for an applied `Span`.
    ## `original_slice` is the text the span removed from the old string
    ## (e.g. from `slice_exact(old, span.start, span.old_end)`); its byte
    ## length must match the span's old range, so a length-mismatched
    ## slice is refused instead of building a wrong undo. Only the
    ## length is checked: a same-length slice from a stale revision
    ## still passes, so callers must verify the text revision. Applying the
    ## result to the new string with the old string as the source
    ## (`apply_span(new, invert(span, original_slice), old)`) restores
    ## the original text.
    invert : Span, Str -> Try(Span, ReplaceFailure)
    invert = |span, original_slice| {
        slice_bytes = Str.count_utf8_bytes(original_slice)
        if slice_bytes > max_bytes { Err(ReplaceFailure.TooManyBytes) }
        else if span.old_end < span.start or span.new_end < span.start {
            Err(ReplaceFailure.InvalidRange)
        } else if slice_bytes != span.old_end - span.start {
            Err(ReplaceFailure.InvalidRange)
        } else {
            Ok({ start: span.start, old_end: span.new_end, new_end: span.old_end })
        }
    }

    ## Smallest whole-scalar half-open byte range enclosing `[lo, hi)`.
    ## Rounds `lo` down and `hi` up to scalar boundaries without exceeding string length.
    snap_window : Str, U64, U64 -> Try(ByteRange, WindowFailure)
    snap_window = |text, lo, hi| {
        bytes = Str.to_utf8(text)
        length = List.len(bytes)
        if length > 4096 { Err(WindowFailure.TooManyBytes) }
        else if lo > hi or hi > length { Err(WindowFailure.InvalidRange) }
        else {
            start = front_boundary(bytes, bytes, lo)
            stop = advance_boundary(bytes, hi)
            Ok({ start, stop })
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

count_utf16_units : List(U8) -> U64
count_utf16_units = |bytes| List.fold(bytes, 0.U64, |units, byte|
    if byte >= 240 { units + 2 }
    else if byte < 128 or byte >= 192 { units + 1 }
    else { units })

expect EditSpan.max_bytes == 4096

expect match (EditSpan.between("same", "same"), EditSpan.between("same", "some")) {
    (Ok(eq_span), Ok(diff_span)) => EditSpan.is_empty(eq_span) and !EditSpan.is_empty(diff_span)
    _ => Bool.False
}

expect match (
    EditSpan.is_boundary("aé🙂z", 0),
    EditSpan.is_boundary("aé🙂z", 1),
    EditSpan.is_boundary("aé🙂z", 2),
    EditSpan.is_boundary("aé🙂z", 3),
    EditSpan.is_boundary("aé🙂z", 4),
    EditSpan.is_boundary("aé🙂z", 7),
    EditSpan.is_boundary("aé🙂z", 8),
    EditSpan.is_boundary("aé🙂z", 9),
) {
    (Ok(b0), Ok(b1), Ok(b2), Ok(b3), Ok(b4), Ok(b7), Ok(b8), Ok(b9)) =>
        b0 and b1 and !b2 and b3 and !b4 and b7 and b8 and !b9
    _ => Bool.False
}

expect match (
    EditSpan.utf16_len(""),
    EditSpan.utf16_len("aé🙂z"),
    EditSpan.byte_range_to_utf16("aé🙂z", 3, 7),
    EditSpan.byte_range_to_utf16("aé🙂z", 1, 8),
    EditSpan.byte_range_to_utf16("aé🙂z", 2, 7),
    EditSpan.byte_range_to_utf16("aé🙂z", 7, 3),
) {
    (Ok(0), Ok(5), Ok(emoji), Ok(tail), Err(EditSpan.ReplaceFailure.SplitScalar), Err(EditSpan.ReplaceFailure.InvalidRange)) =>
        emoji.start == 2 and emoji.stop == 4 and tail.start == 1 and tail.stop == 5
    _ => Bool.False
}

expect {
    old = "aé🙂z"
    new = "aé🚀!z"
    round_trip = match EditSpan.between(old, new) {
        Err(_) => Bool.False
        Ok(span) => {
            applied_ok = match EditSpan.apply_span(old, span, new) {
                Ok(out) => out == new
                Err(_) => Bool.False
            }
            applied_ok
                and EditSpan.old_len(span) == 4
                and EditSpan.new_len(span) == 5
                and EditSpan.map_offset(span, 1) == 1
                and EditSpan.map_offset(span, 4) == 8
                and EditSpan.map_offset(span, 7) == 8
                and EditSpan.map_offset(span, 8) == 9
        }
    }
    snap_ok = match (EditSpan.snap_window("aé🙂z", 2, 5), EditSpan.snap_window("aé🙂z", 5, 2)) {
        (Ok(w), Err(EditSpan.WindowFailure.InvalidRange)) => w.start == 1 and w.stop == 7
        _ => Bool.False
    }
    round_trip and snap_ok
}

undo_round_trip : Str, Str -> Bool
undo_round_trip = |old, new| match EditSpan.between(old, new) {
    Err(_) => Bool.False
    Ok(span) => match EditSpan.slice_exact(old, span.start, span.old_end) {
        Err(_) => Bool.False
        Ok(original_slice) => match EditSpan.invert(span, original_slice) {
            Err(_) => Bool.False
            Ok(undo) => match (EditSpan.apply_span(old, span, new), EditSpan.apply_span(new, undo, old)) {
                (Ok(applied), Ok(restored)) =>
                    applied == new
                        and restored == old
                        and undo.start == span.start
                        and undo.old_end == span.new_end
                        and undo.new_end == span.old_end
                _ => Bool.False
            }
        }
    }
}

expect undo_round_trip("aé🙂z", "aé🚀!z")
    and undo_round_trip("hello world", "hello brave world")
    and undo_round_trip("hello brave world", "hello world")
    and undo_round_trip("same", "same")
    and undo_round_trip("", "inserted")
    and undo_round_trip("deleted", "")

expect match (
    EditSpan.invert({ start: 1, old_end: 3, new_end: 5 }, "é"),
    EditSpan.invert({ start: 1, old_end: 3, new_end: 5 }, "x"),
    EditSpan.invert({ start: 3, old_end: 1, new_end: 5 }, ""),
) {
    (Ok(undo), Err(EditSpan.ReplaceFailure.InvalidRange), Err(EditSpan.ReplaceFailure.InvalidRange)) =>
        undo.start == 1 and undo.old_end == 5 and undo.new_end == 3
    _ => Bool.False
}

expect match EditSpan.between("hello", "hello") {
    Ok(span) => EditSpan.is_empty(span) and EditSpan.deleted_bytes(span) == 0 and EditSpan.inserted_bytes(span) == 0 and EditSpan.net_byte_delta(span) == 0
    Err(_) => Bool.False
}
expect match EditSpan.between("hello world", "hello Roc world") {
    Ok(span) => !EditSpan.is_empty(span) and EditSpan.deleted_bytes(span) == 0 and EditSpan.inserted_bytes(span) == 4 and EditSpan.net_byte_delta(span) == 4
    Err(_) => Bool.False
}
expect match EditSpan.between("abcdef", "af") {
    Ok(span) => EditSpan.deleted_bytes(span) == 4 and EditSpan.inserted_bytes(span) == 0 and EditSpan.net_byte_delta(span) == -4
    Err(_) => Bool.False
}
