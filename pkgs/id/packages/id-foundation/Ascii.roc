## ASCII byte primitives shared by packages: bounds-safe byte reads and
## whitespace trimming over UTF-8 bytes (space, tab, line feed, carriage return).
Ascii := {}.{
    ## The byte at `idx`, or 0 past the end.
    byte_at : List(U8), U64 -> U8
    byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

    ## Space, tab, line feed or carriage return.
    is_whitespace : U8 -> Bool
    is_whitespace = |b| b == 32 or b == 9 or b == 10 or b == 13

    ## The first index from `pos` up to `n` that is not whitespace, or `n`.
    skip_whitespace : List(U8), U64, U64 -> U64
    skip_whitespace = |bytes, pos, n| {
        if pos >= n {
            n
        } else if is_whitespace(byte_at(bytes, pos)) {
            skip_whitespace(bytes, pos + 1, n)
        } else {
            pos
        }
    }

    ## One past the last byte before `end` that is not whitespace, or 0.
    trim_end_index : List(U8), U64 -> U64
    trim_end_index = |bytes, end| {
        if end == 0 {
            0
        } else if is_whitespace(byte_at(bytes, end - 1)) {
            trim_end_index(bytes, end - 1)
        } else {
            end
        }
    }

    ## `text` without leading or trailing ASCII whitespace.
    trim : Str -> Str
    trim = |text| {
        bytes = Str.to_utf8(text)
        n = List.len(bytes)
        start = skip_whitespace(bytes, 0, n)
        end = trim_end_index(bytes, n)
        slice = if start >= end { [] } else { List.sublist(bytes, { start, len: end - start }) }
        match Str.from_utf8(slice) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

expect Ascii.byte_at([65, 66], 1) == 66
expect Ascii.byte_at([65, 66], 2) == 0
expect Ascii.is_whitespace(9) and Ascii.is_whitespace(13) and !Ascii.is_whitespace(65)
expect Ascii.skip_whitespace([32, 9, 65, 32], 0, 4) == 2
expect Ascii.skip_whitespace([32, 32], 0, 2) == 2
expect Ascii.trim_end_index([65, 32, 10], 3) == 1
expect Ascii.trim("  hello world \t\n") == "hello world"
expect Ascii.trim(" \r\n ") == ""
expect Ascii.trim("café") == "café"
