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

    SlugPreview := { slug : Str, omitted_words : U64 }.{}

    ## Keep the largest leading sequence of whole words under the output budget.
    ## Hyphens count toward output; input validation always uses the full input.
    slug_preview : Str, U64, U64 -> Try(SlugPreview, [OverByteBudget])
    slug_preview = |text, input_budget, output_budget| match split(text, input_budget) {
        Err(reason) => Err(reason)
        Ok(words) => {
            picked = List.fold_until(words, { words: [], bytes: 0.U64 }, |state, word| {
                size = Str.count_utf8_bytes(word) + (if List.is_empty(state.words) { 0 } else { 1 })
                if size > output_budget - state.bytes { Break(state) }
                else { Continue({ words: List.append(state.words, word), bytes: state.bytes + size }) }
            })
            Ok({ slug: Str.join_with(picked.words, "-"), omitted_words: List.len(words) - List.len(picked.words) })
        }
    }

    ## Render an already-tokenized list of lowercase ASCII words in the requested style.
    format_words : List(Str), Style -> Str
    format_words = |words, style| match style {
        Style.Kebab => Str.join_with(words, "-")
        Style.Snake => Str.join_with(words, "_")
        Style.Dot => Str.join_with(words, ".")
        Style.Camel => Str.join_with(List.map_with_index(words, |word, i| if i == 0 { word } else { capitalize(word) }), "")
        Style.Pascal => Str.join_with(List.map(words, capitalize), "")
        Style.Title => Str.join_with(List.map(words, capitalize), " ")
        Style.Constant => Str.join_with(List.map(words, upper_word), "_")
    }

    ## Render the bounded words without changing tokenization.
    convert : Str, U64, Style -> Try(Str, [OverByteBudget])
    convert = |text, limit, style| match split(text, limit) {
        Err(reason) => Err(reason)
        Ok(words) => Ok(format_words(words, style))
    }

    ## Split bounded ASCII words and join them with a caller-chosen separator.
    join : Str, U64, Str -> Try(Str, [OverByteBudget])
    join = |text, limit, separator| match split(text, limit) {
        Err(reason) => Err(reason)
        Ok(words) => Ok(Str.join_with(words, separator))
    }

    ## Count tokenized ASCII words within the caller's byte budget.
    word_count : Str, U64 -> Try(U64, [OverByteBudget])
    word_count = |text, limit| match split(text, limit) {
        Err(reason) => Err(reason)
        Ok(words) => Ok(List.len(words))
    }

    ## Check whether non-empty text within budget is a valid ASCII identifier
    ## ([A-Za-z_][A-Za-z0-9_]*).
    is_ascii_identifier : Str, U64 -> Try(Bool, [OverByteBudget])
    is_ascii_identifier = |text, max_bytes| {
        limit = if max_bytes < 4096 { max_bytes } else { 4096 }
        if Str.count_utf8_bytes(text) > limit { Err(OverByteBudget) }
        else {
            bytes = Str.to_utf8(text)
            if List.is_empty(bytes) { Ok(Bool.False) }
            else {
                valid = List.fold_with_index(bytes, Bool.True, |ok, byte, index| {
                    if !ok { Bool.False }
                    else if index == 0 { is_upper(byte) or is_lower(byte) or byte == 95 }
                    else { is_upper(byte) or is_lower(byte) or is_digit(byte) or byte == 95 }
                })
                Ok(valid)
            }
        }
    }

    ## Whether non-empty text within budget is already in canonical kebab-case.
    is_kebab_case : Str, U64 -> Try(Bool, [OverByteBudget])
    is_kebab_case = |text, limit| match convert(text, limit, Style.Kebab) {
        Err(reason) => Err(reason)
        Ok(rendered) => Ok(Str.count_utf8_bytes(text) > 0 and rendered == text)
    }

    ## Whether non-empty text within budget is already in canonical snake_case.
    is_snake_case : Str, U64 -> Try(Bool, [OverByteBudget])
    is_snake_case = |text, limit| match convert(text, limit, Style.Snake) {
        Err(reason) => Err(reason)
        Ok(rendered) => Ok(Str.count_utf8_bytes(text) > 0 and rendered == text)
    }

    ## Whether non-empty text within budget is already in canonical CONSTANT_CASE.
    is_constant_case : Str, U64 -> Try(Bool, [OverByteBudget])
    is_constant_case = |text, limit| match convert(text, limit, Style.Constant) {
        Err(reason) => Err(reason)
        Ok(rendered) => Ok(Str.count_utf8_bytes(text) > 0 and rendered == text)
    }

    ## Whether non-empty text within budget is already in canonical camelCase.
    is_camel_case : Str, U64 -> Try(Bool, [OverByteBudget])
    is_camel_case = |text, limit| match convert(text, limit, Style.Camel) {
        Err(reason) => Err(reason)
        Ok(rendered) => Ok(Str.count_utf8_bytes(text) > 0 and rendered == text)
    }

    ## Whether non-empty text within budget is already in canonical PascalCase.
    is_pascal_case : Str, U64 -> Try(Bool, [OverByteBudget])
    is_pascal_case = |text, limit| match convert(text, limit, Style.Pascal) {
        Err(reason) => Err(reason)
        Ok(rendered) => Ok(Str.count_utf8_bytes(text) > 0 and rendered == text)
    }

    ## Whether non-empty text within budget is already in canonical dot.case.
    is_dot_case : Str, U64 -> Try(Bool, [OverByteBudget])
    is_dot_case = |text, limit| match convert(text, limit, Style.Dot) {
        Err(reason) => Err(reason)
        Ok(rendered) => Ok(Str.count_utf8_bytes(text) > 0 and rendered == text)
    }

    ## Whether non-empty text within budget is already in canonical Title Case.
    is_title_case : Str, U64 -> Try(Bool, [OverByteBudget])
    is_title_case = |text, limit| match convert(text, limit, Style.Title) {
        Err(reason) => Err(reason)
        Ok(rendered) => Ok(Str.count_utf8_bytes(text) > 0 and rendered == text)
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

expect AsciiWords.convert("HTTPServer2Config", 64, AsciiWords.Style.Kebab) == Ok("http-server2-config")
expect AsciiWords.convert("HTTPServer2Config", 64, AsciiWords.Style.Snake) == Ok("http_server2_config")
expect AsciiWords.convert("HTTPServer2Config", 64, AsciiWords.Style.Dot) == Ok("http.server2.config")
expect AsciiWords.convert("HTTPServer2Config", 64, AsciiWords.Style.Camel) == Ok("httpServer2Config")
expect AsciiWords.convert("HTTPServer2Config", 64, AsciiWords.Style.Pascal) == Ok("HttpServer2Config")
expect AsciiWords.convert("HTTPServer2Config", 64, AsciiWords.Style.Title) == Ok("Http Server2 Config")
expect AsciiWords.convert("HTTPServer2Config", 64, AsciiWords.Style.Constant) == Ok("HTTP_SERVER2_CONFIG")
expect AsciiWords.join("helloWorld_42", 64, "/") == Ok("hello/world/42")
expect AsciiWords.word_count("helloWorld_42", 64) == Ok(3)
expect AsciiWords.word_count("too-long", 3) == Err(OverByteBudget)
expect AsciiWords.is_ascii_identifier("_valid_id9", 64) == Ok(Bool.True)
expect AsciiWords.is_ascii_identifier("9invalid", 64) == Ok(Bool.False)
expect AsciiWords.is_ascii_identifier("", 64) == Ok(Bool.False)
expect AsciiWords.is_ascii_identifier("has-dash", 64) == Ok(Bool.False)
expect AsciiWords.is_kebab_case("http-server2-config", 64) == Ok(Bool.True)
expect AsciiWords.is_kebab_case("http--server", 64) == Ok(Bool.False)
expect AsciiWords.is_kebab_case("", 64) == Ok(Bool.False)
expect AsciiWords.is_snake_case("http_server2_config", 64) == Ok(Bool.True)
expect AsciiWords.is_snake_case("Http_Server", 64) == Ok(Bool.False)
expect AsciiWords.is_constant_case("HTTP_SERVER2_CONFIG", 64) == Ok(Bool.True)
expect AsciiWords.is_constant_case("http_server", 64) == Ok(Bool.False)
expect AsciiWords.is_camel_case("httpServer2Config", 64) == Ok(Bool.True)
expect AsciiWords.is_camel_case("HttpServer2Config", 64) == Ok(Bool.False)
expect AsciiWords.is_pascal_case("HttpServer2Config", 64) == Ok(Bool.True)
expect AsciiWords.is_pascal_case("httpServer2Config", 64) == Ok(Bool.False)
expect AsciiWords.is_dot_case("http.server2.config", 64) == Ok(Bool.True)
expect AsciiWords.is_dot_case("http..server", 64) == Ok(Bool.False)
expect AsciiWords.is_dot_case("", 64) == Ok(Bool.False)
expect AsciiWords.is_title_case("Http Server2 Config", 64) == Ok(Bool.True)
expect AsciiWords.is_title_case("http server2 config", 64) == Ok(Bool.False)
expect AsciiWords.is_title_case("", 64) == Ok(Bool.False)
