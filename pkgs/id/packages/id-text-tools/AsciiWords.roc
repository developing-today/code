## Bounded ASCII words and slugs. This is not Unicode normalization.
AsciiWords := {}.{
    split : Str, U64 -> Try(List(Str), [OverByteBudget])
    split = |text, max_bytes| {
        limit = if max_bytes < 4096 { max_bytes } else { 4096 }
        if Str.count_utf8_bytes(text) > limit { Err(OverByteBudget) }
        else {
            bytes = Str.to_utf8(text)
            done = List.fold_with_index(bytes, { words: [], current: [], previous: 0 }, |state, byte, index| {
                alnum = is_upper(byte) or is_lower(byte) or is_digit(byte)
                next = List.get(bytes, index + 1) ?? 0
                boundary = is_upper(byte) and (
                    is_lower(state.previous) or is_digit(state.previous) or
                    (is_upper(state.previous) and is_lower(next))
                )
                if !alnum { flush(state) }
                else {
                    base = if boundary { flush(state) } else { state }
                    lower = if is_upper(byte) { byte + 32 } else { byte }
                    { ..base, current: List.append(base.current, lower), previous: byte }
                }
            })
            Ok(List.map(flush(done).words, Str.from_utf8_lossy))
        }
    }

    slug : Str, U64 -> Try(Str, [OverByteBudget])
    slug = |text, limit| match split(text, limit) {
        Ok(words) => Ok(Str.join_with(words, "-"))
        Err(reason) => Err(reason)
    }
}

is_upper : U8 -> Bool
is_upper = |byte| byte >= 65 and byte <= 90

is_lower : U8 -> Bool
is_lower = |byte| byte >= 97 and byte <= 122

is_digit : U8 -> Bool
is_digit = |byte| byte >= 48 and byte <= 57

flush : { words : List(List(U8)), current : List(U8), previous : U8 } ->
    { words : List(List(U8)), current : List(U8), previous : U8 }
flush = |state| {
    words = if List.is_empty(state.current) { state.words } else { List.append(state.words, state.current) }
    { words, current: [], previous: 0 }
}
