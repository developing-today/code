## Bounded ASCII words and slugs. This is not Unicode normalization.
AsciiWords := {}.{
    Style := [Kebab, Snake, Dot, Camel, Pascal, Title, Constant].{}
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

    ## Render the bounded words without changing tokenization.
    convert : Str, U64, Style -> Try(Str, [OverByteBudget])
    convert = |text, limit, style| match split(text, limit) {
        Err(reason) => Err(reason)
        Ok(words) => Ok(match style {
            Style.Kebab => Str.join_with(words, "-")
            Style.Snake => Str.join_with(words, "_")
            Style.Dot => Str.join_with(words, ".")
            Style.Camel => Str.join_with(List.map_with_index(words, |word, i| if i == 0 { word } else { capitalize(word) }), "")
            Style.Pascal => Str.join_with(List.map(words, capitalize), "")
            Style.Title => Str.join_with(List.map(words, capitalize), " ")
            Style.Constant => Str.join_with(List.map(words, upper_word), "_")
        })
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

capitalize : Str -> Str
capitalize = |word| Str.from_utf8_lossy(List.map_with_index(Str.to_utf8(word), |byte, i|
    if i == 0 and is_lower(byte) { byte - 32 } else { byte }))

upper_word : Str -> Str
upper_word = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |byte|
    if is_lower(byte) { byte - 32 } else { byte }))
