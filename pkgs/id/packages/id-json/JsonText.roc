## Check and reformat JSON text without building a value tree, so tokens
## keep their exact spelling: `1.50` stays `1.50` and `"\u0041"` stays as
## written. Positions count UTF-8 bytes from 1.
JsonText := {}.{
    ## The document with two-space indents, one line per member or element,
    ## as `JSON.stringify(value, null, 2)` lays it out, or why it is not JSON.
    format : Str -> Try(List(Str), { at : U64, why : Str })
    format = |text| format_lines(text)

    ## The members of a JSON object, each value as its exact JSON text, or
    ## an empty list when the text is not a valid object.
    members : Str -> List({ key : Str, value : Str })
    members = |text| members_of(text)

    ## The text of a JSON string token with its quotes removed and escapes
    ## decoded; other values are returned as written.
    plain : Str -> Str
    plain = |raw| plain_text(raw)

    ## True when `text` is a valid RFC 8259 JSON document.
    is_valid : Str -> Bool
    is_valid = |text| match compact_text(text) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## The document in compact single-line form with all insignificant
    ## whitespace removed and every token spelling preserved, or why it is
    ## not JSON.
    compact : Str -> Try(Str, { at : U64, why : Str })
    compact = |text| compact_text(text)

    ## Look up the first top-level member with decoded key `name` in a valid
    ## JSON object, returning its exact JSON value text.
    member : Str, Str -> Try(Str, [NotFound])
    member = |text, name| member_of(text, name)

    ## True when `text` is a valid JSON object containing top-level key `name`.
    has_member : Str, Str -> Bool
    has_member = |text, name| match member_of(text, name) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }

    ## Look up the first top-level member with decoded key `name` and decode
    ## JSON string escapes via `plain`; non-string values are returned verbatim.
    member_plain : Str, Str -> Try(Str, [NotFound])
    member_plain = |text, name| match member_of(text, name) {
        Ok(raw) => Ok(plain_text(raw))
        Err(NotFound) => Err(NotFound)
    }

    ## Top-level decoded keys of a valid JSON object in source order, or `[]`
    ## when `text` is not a valid object.
    keys : Str -> List(Str)
    keys = |text| List.map(members_of(text), |entry| entry.key)

    ## True when `text` is a valid JSON document whose root value is an object.
    is_object : Str -> Bool
    is_object = |text| match compact_text(text) {
        Ok(compacted) => Str.starts_with(compacted, "{")
        Err(_) => Bool.False
    }

    ## True when `text` is a valid JSON document whose root value is an array.
    is_array : Str -> Bool
    is_array = |text| match compact_text(text) {
        Ok(compacted) => Str.starts_with(compacted, "[")
        Err(_) => Bool.False
    }

    ## Top-level elements of a valid JSON array, each as its exact JSON text,
    ## or an empty list when `text` is not a valid array.
    elements : Str -> List(Str)
    elements = |text| elements_of(text)

    ## Look up the `index`-th top-level element of a valid JSON array, returning
    ## its exact JSON value text.
    element : Str, U64 -> Try(Str, [NotFound])
    element = |text, index| match List.get(elements_of(text), index) {
        Ok(value) => Ok(value)
        Err(_) => Err(NotFound)
    }

    ## Encode a Roc string as an RFC 8259 JSON string token with surrounding
    ## double quotes and control characters escaped.
    quote : Str -> Str
    quote = |text| quote_text(text)

    ## Count top-level members in a valid JSON object.
    member_count : Str -> Try(U64, [NotAnObject])
    member_count = |text| if is_object(text) { Ok(List.len(members_of(text))) } else { Err(NotAnObject) }

    ## Count top-level elements in a valid JSON array.
    element_count : Str -> Try(U64, [NotAnArray])
    element_count = |text| if is_array(text) { Ok(List.len(elements_of(text))) } else { Err(NotAnArray) }

    ## Walk nested JSON objects by a sequence of decoded keys, returning the
    ## exact JSON value text at the leaf (or the validated root when `path` is empty).
    get_path : Str, List(Str) -> Try(Str, [NotFound])
    get_path = |text, path| {
        if List.is_empty(path) {
            if is_valid(text) { Ok(text) } else { Err(NotFound) }
        } else {
            walk_path(text, path, 0)
        }
    }

    ## Walk nested JSON objects via `get_path` and decode JSON string escapes
    ## with `plain`; non-string values are returned verbatim.
    get_path_plain : Str, List(Str) -> Try(Str, [NotFound])
    get_path_plain = |text, path| match get_path(text, path) {
        Ok(raw) => Ok(plain_text(raw))
        Err(NotFound) => Err(NotFound)
    }

    ## True when `text` is a valid JSON document whose root value is a string.
    is_string : Str -> Bool
    is_string = |text| match compact_text(text) {
        Ok(compacted) => Str.starts_with(compacted, "\"")
        Err(_) => Bool.False
    }

    ## True when `text` is a valid JSON document whose root value is `null`.
    is_null : Str -> Bool
    is_null = |text| match compact_text(text) {
        Ok(compacted) => compacted == "null"
        Err(_) => Bool.False
    }

    ## True when `text` is a valid JSON document whose root value is `true` or `false`.
    is_bool : Str -> Bool
    is_bool = |text| match compact_text(text) {
        Ok(compacted) => compacted == "true" or compacted == "false"
        Err(_) => Bool.False
    }

    ## Look up the `index`-th top-level element of a valid JSON array and decode
    ## JSON string escapes via `plain`; non-string values are returned verbatim.
    element_plain : Str, U64 -> Try(Str, [NotFound])
    element_plain = |text, index| match element(text, index) {
        Ok(raw) => Ok(plain_text(raw))
        Err(NotFound) => Err(NotFound)
    }

    ## True when `text` is valid JSON and every key in `path` resolves via `get_path`.
    has_path : Str, List(Str) -> Bool
    has_path = |text, path| match get_path(text, path) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
}

format_lines : Str -> Try(List(Str), { at : U64, why : Str })
format_lines = |text| {
    bytes = Str.to_utf8(text)
    match tokenize(bytes, 0, []) {
        Err(e) => Err(e)
        Ok(tokens) => match layout(bytes, tokens, 0, { stack: [], want: Value, out: "" }) {
            Err(e) => Err(e)
            Ok(out) => Ok(Str.split_on(out, "\n"))
        }
    }
}

compact_text : Str -> Try(Str, { at : U64, why : Str })
compact_text = |text| {
    bytes = Str.to_utf8(text)
    match tokenize(bytes, 0, []) {
        Err(e) => Err(e)
        Ok(tokens) => compact_layout(bytes, tokens, 0, { stack: [], want: Value, out: "" })
    }
}

member_of : Str, Str -> Try(Str, [NotFound])
member_of = |text, name| {
    match List.find_first(members_of(text), |entry| entry.key == name) {
        Ok(entry) => Ok(entry.value)
        Err(_) => Err(NotFound)
    }
}

walk_path : Str, List(Str), U64 -> Try(Str, [NotFound])
walk_path = |current, path, i| match List.get(path, i) {
    Err(_) => Ok(current)
    Ok(key) => match member_of(current, key) {
        Ok(next) => walk_path(next, path, i + 1)
        Err(NotFound) => Err(NotFound)
    }
}

members_of : Str -> List({ key : Str, value : Str })
members_of = |text| {
    bytes = Str.to_utf8(text)
    match tokenize(bytes, 0, []) {
        Ok(tokens) => match compact_layout(bytes, tokens, 0, { stack: [], want: Value, out: "" }) {
            Ok(_) => match List.first(tokens) {
                Ok(first) if first.kind == Open(123) => gather(bytes, tokens, 1, [])
                _ => []
            }
            Err(_) => []
        }
        Err(_) => []
    }
}

elements_of : Str -> List(Str)
elements_of = |text| {
    bytes = Str.to_utf8(text)
    match tokenize(bytes, 0, []) {
        Ok(tokens) => match compact_layout(bytes, tokens, 0, { stack: [], want: Value, out: "" }) {
            Ok(_) => match List.first(tokens) {
                Ok(first) if first.kind == Open(91) => gather_elements(bytes, tokens, 1, [])
                _ => []
            }
            Err(_) => []
        }
        Err(_) => []
    }
}

quote_text : Str -> Str
quote_text = |text| {
    escaped = escape_bytes(Str.to_utf8(text), 0, [34])
    Str.from_utf8_lossy(List.append(escaped, 34))
}

hex_lower : U8 -> U8
hex_lower = |n| if n < 10 { 48 + n } else { 87 + n }

escape_bytes : List(U8), U64, List(U8) -> List(U8)
escape_bytes = |bytes, i, out| {
    if i >= List.len(bytes) {
        out
    } else {
        c = at(bytes, i)
        next = if c == 34 {
            List.concat(out, [92, 34])
        } else if c == 92 {
            List.concat(out, [92, 92])
        } else if c == 8 {
            List.concat(out, [92, 98])
        } else if c == 12 {
            List.concat(out, [92, 102])
        } else if c == 10 {
            List.concat(out, [92, 110])
        } else if c == 13 {
            List.concat(out, [92, 114])
        } else if c == 9 {
            List.concat(out, [92, 116])
        } else if c < 32 {
            List.concat(out, [92, 117, 48, 48, hex_lower(c / 16), hex_lower(c % 16)])
        } else {
            List.append(out, c)
        }
        escape_bytes(bytes, i + 1, next)
    }
}

plain_text : Str -> Str
plain_text = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) >= 2 and List.first(bytes) == Ok(34) and List.last(bytes) == Ok(34) {
        Str.from_utf8_lossy(unescape(List.sublist(bytes, { start: 1, len: List.len(bytes) - 2 }), 0, []))
    } else {
        raw
    }
}

Kind : [Open(U8), Close(U8), Colon, Comma, Text, Number, Word]

Token : { kind : Kind, start : U64, stop : U64 }

Expect : [Value, Key, Colon, Next, End]

at : List(U8), U64 -> U8
at = |bytes, i| List.get(bytes, i) ?? 0

is_digit : U8 -> Bool
is_digit = |c| c >= 48 and c <= 57

problem : U64, Str -> Try(a, { at : U64, why : Str })
problem = |offset, why| Err({ at: offset + 1, why })

tokenize : List(U8), U64, List(Token) -> Try(List(Token), { at : U64, why : Str })
tokenize = |bytes, i, out| {
    c = at(bytes, i)
    if i >= List.len(bytes) {
        Ok(out)
    } else if c == 32 or c == 9 or c == 10 or c == 13 {
        tokenize(bytes, i + 1, out)
    } else if c == 123 or c == 91 {
        tokenize(bytes, i + 1, List.append(out, { kind: Open(c), start: i, stop: i + 1 }))
    } else if c == 125 or c == 93 {
        tokenize(bytes, i + 1, List.append(out, { kind: Close(c), start: i, stop: i + 1 }))
    } else if c == 58 {
        tokenize(bytes, i + 1, List.append(out, { kind: Colon, start: i, stop: i + 1 }))
    } else if c == 44 {
        tokenize(bytes, i + 1, List.append(out, { kind: Comma, start: i, stop: i + 1 }))
    } else if c == 34 {
        match string_end(bytes, i + 1) {
            Ok(stop) => tokenize(bytes, stop, List.append(out, { kind: Text, start: i, stop }))
            Err(e) => Err(e)
        }
    } else if c == 45 or is_digit(c) {
        match number_end(bytes, i) {
            Ok(stop) => tokenize(bytes, stop, List.append(out, { kind: Number, start: i, stop }))
            Err(e) => Err(e)
        }
    } else {
        match List.find_first(["true", "false", "null"], |w| word_at(bytes, i, w)) {
            Ok(w) => tokenize(bytes, i + Str.count_utf8_bytes(w), List.append(out, { kind: Word, start: i, stop: i + Str.count_utf8_bytes(w) }))
            Err(_) => problem(i, "unexpected character")
        }
    }
}

word_at : List(U8), U64, Str -> Bool
word_at = |bytes, i, w| List.sublist(bytes, { start: i, len: Str.count_utf8_bytes(w) }) == Str.to_utf8(w)

string_end : List(U8), U64 -> Try(U64, { at : U64, why : Str })
string_end = |bytes, i| {
    c = at(bytes, i)
    if i >= List.len(bytes) {
        problem(i, "unterminated string")
    } else if c == 34 {
        Ok(i + 1)
    } else if c == 92 {
        e = at(bytes, i + 1)
        if e == 117 {
            if List.all(List.sublist(bytes, { start: i + 2, len: 4 }), is_hex) and i + 6 <= List.len(bytes) { string_end(bytes, i + 6) } else { problem(i, "bad \\u escape") }
        } else if e == 34 or e == 92 or e == 47 or e == 98 or e == 102 or e == 110 or e == 114 or e == 116 {
            string_end(bytes, i + 2)
        } else {
            problem(i, "bad escape")
        }
    } else if c < 32 {
        problem(i, "control character in string")
    } else {
        string_end(bytes, i + 1)
    }
}

is_hex : U8 -> Bool
is_hex = |c| is_digit(c) or (c >= 97 and c <= 102) or (c >= 65 and c <= 70)

digits_end : List(U8), U64 -> U64
digits_end = |bytes, i| if is_digit(at(bytes, i)) { digits_end(bytes, i + 1) } else { i }

## RFC 8259 numbers: -?(0|[1-9][0-9]*)(.[0-9]+)?([eE][+-]?[0-9]+)?
number_end : List(U8), U64 -> Try(U64, { at : U64, why : Str })
number_end = |bytes, i| {
    sign = if at(bytes, i) == 45 { i + 1 } else { i }
    lead = at(bytes, sign)
    if !is_digit(lead) or sign >= List.len(bytes) {
        problem(sign, "bad number")
    } else {
        whole = if lead == 48 { sign + 1 } else { digits_end(bytes, sign) }
        dotted = at(bytes, whole) == 46
        fraction = if dotted { digits_end(bytes, whole + 1) } else { whole }
        if dotted and fraction == whole + 1 {
            problem(fraction, "bad number")
        } else if at(bytes, fraction) == 101 or at(bytes, fraction) == 69 {
            signed = if at(bytes, fraction + 1) == 43 or at(bytes, fraction + 1) == 45 { fraction + 2 } else { fraction + 1 }
            stop = digits_end(bytes, signed)
            if stop == signed { problem(stop, "bad number") } else { Ok(stop) }
        } else {
            Ok(fraction)
        }
    }
}

Layout : { stack : List(U8), want : Expect, out : Str }

indent : U64 -> Str
indent = |depth| Str.from_utf8_lossy(List.repeat(32, depth * 2))

slice : List(U8), Token -> Str
slice = |bytes, token| Str.from_utf8_lossy(List.sublist(bytes, { start: token.start, len: token.stop - token.start }))

## After a complete value: the document ends, or a comma or close follows.
settled : Layout -> Layout
settled = |s| if List.is_empty(s.stack) { { ..s, want: End } } else { { ..s, want: Next } }

layout : List(U8), List(Token), U64, Layout -> Try(Str, { at : U64, why : Str })
layout = |bytes, tokens, i, s| match List.get(tokens, i) {
    Err(_) => if s.want == End { Ok(s.out) } else { problem(List.len(bytes), "unexpected end") }
    Ok(token) => {
        depth = List.len(s.stack)
        match s.want {
            End => problem(token.start, "unexpected text after the end")
            Value => match token.kind {
                Open(c) => {
                    close = c + 2
                    empty = if c == 123 { "{}" } else { "[]" }
                    match List.get(tokens, i + 1) {
                        Ok(after) if after.kind == Close(close) => layout(bytes, tokens, i + 2, settled({ ..s, out: "${s.out}${empty}" }))
                        _ => layout(bytes, tokens, i + 1, { stack: List.append(s.stack, c), want: if c == 123 { Key } else { Value }, out: "${s.out}${slice(bytes, token)}\n${indent(depth + 1)}" })
                    }
                }
                Close(_) => problem(token.start, "expected a value")
                Colon => problem(token.start, "expected a value")
                Comma => problem(token.start, "expected a value")
                _ => layout(bytes, tokens, i + 1, settled({ ..s, out: "${s.out}${slice(bytes, token)}" }))
            }
            Key => if token.kind == Text { layout(bytes, tokens, i + 1, { ..s, want: Colon, out: "${s.out}${slice(bytes, token)}" }) } else { problem(token.start, "expected a quoted key") }
            Colon => if token.kind == Colon { layout(bytes, tokens, i + 1, { ..s, want: Value, out: "${s.out}: " }) } else { problem(token.start, "expected a colon") }
            Next => {
                top = List.last(s.stack) ?? 0
                if token.kind == Comma {
                    layout(bytes, tokens, i + 1, { ..s, want: if top == 123 { Key } else { Value }, out: "${s.out},\n${indent(depth)}" })
                } else if token.kind == Close(top + 2) {
                    rest = List.drop_last(s.stack, 1)
                    layout(bytes, tokens, i + 1, settled({ stack: rest, want: End, out: "${s.out}\n${indent(depth - 1)}${slice(bytes, token)}" }))
                } else {
                    problem(token.start, "expected a comma or a closing bracket")
                }
            }
        }
    }
}

compact_layout : List(U8), List(Token), U64, Layout -> Try(Str, { at : U64, why : Str })
compact_layout = |bytes, tokens, i, s| match List.get(tokens, i) {
    Err(_) => if s.want == End { Ok(s.out) } else { problem(List.len(bytes), "unexpected end") }
    Ok(token) => match s.want {
        End => problem(token.start, "unexpected text after the end")
        Value => match token.kind {
            Open(c) => {
                close = c + 2
                empty = if c == 123 { "{}" } else { "[]" }
                match List.get(tokens, i + 1) {
                    Ok(after) if after.kind == Close(close) => compact_layout(bytes, tokens, i + 2, settled({ ..s, out: "${s.out}${empty}" }))
                    _ => compact_layout(bytes, tokens, i + 1, { stack: List.append(s.stack, c), want: if c == 123 { Key } else { Value }, out: "${s.out}${slice(bytes, token)}" })
                }
            }
            Close(_) => problem(token.start, "expected a value")
            Colon => problem(token.start, "expected a value")
            Comma => problem(token.start, "expected a value")
            _ => compact_layout(bytes, tokens, i + 1, settled({ ..s, out: "${s.out}${slice(bytes, token)}" }))
        }
        Key => if token.kind == Text { compact_layout(bytes, tokens, i + 1, { ..s, want: Colon, out: "${s.out}${slice(bytes, token)}" }) } else { problem(token.start, "expected a quoted key") }
        Colon => if token.kind == Colon { compact_layout(bytes, tokens, i + 1, { ..s, want: Value, out: "${s.out}:" }) } else { problem(token.start, "expected a colon") }
        Next => {
            top = List.last(s.stack) ?? 0
            if token.kind == Comma {
                compact_layout(bytes, tokens, i + 1, { ..s, want: if top == 123 { Key } else { Value }, out: "${s.out}," })
            } else if token.kind == Close(top + 2) {
                rest = List.drop_last(s.stack, 1)
                compact_layout(bytes, tokens, i + 1, settled({ stack: rest, want: End, out: "${s.out}${slice(bytes, token)}" }))
            } else {
                problem(token.start, "expected a comma or a closing bracket")
            }
        }
    }
}

## Top-level members of a valid object: key token, colon, then a value
## that runs to the comma or close at depth 1.
gather : List(U8), List(Token), U64, List({ key : Str, value : Str }) -> List({ key : Str, value : Str })
gather = |bytes, tokens, i, out| match (List.get(tokens, i), List.get(tokens, i + 2)) {
    (Ok(key), Ok(first)) if key.kind == Text => {
        last = value_end(tokens, i + 2, 0)
        stop = (List.get(tokens, last) ?? first).stop
        value = Str.from_utf8_lossy(List.sublist(bytes, { start: first.start, len: stop - first.start }))
        gather(bytes, tokens, last + 2, List.append(out, { key: plain_text(slice(bytes, key)), value }))
    }
    _ => out
}

gather_elements : List(U8), List(Token), U64, List(Str) -> List(Str)
gather_elements = |bytes, tokens, i, out| match List.get(tokens, i) {
    Ok(first) if first.kind != Close(93) => {
        last = value_end(tokens, i, 0)
        stop = (List.get(tokens, last) ?? first).stop
        value = Str.from_utf8_lossy(List.sublist(bytes, { start: first.start, len: stop - first.start }))
        gather_elements(bytes, tokens, last + 2, List.append(out, value))
    }
    _ => out
}

## The index of the last token of the value starting at `i`.
value_end : List(Token), U64, U64 -> U64
value_end = |tokens, i, depth| match List.get(tokens, i) {
    Ok(token) => match token.kind {
        Open(_) => value_end(tokens, i + 1, depth + 1)
        Close(_) => if depth <= 1 { i } else { value_end(tokens, i + 1, depth - 1) }
        _ => if depth == 0 { i } else { value_end(tokens, i + 1, depth) }
    }
    Err(_) => i
}

unescape : List(U8), U64, List(U8) -> List(U8)
unescape = |bytes, i, out| {
    c = at(bytes, i)
    if i >= List.len(bytes) {
        out
    } else if c != 92 {
        unescape(bytes, i + 1, List.append(out, c))
    } else {
        e = at(bytes, i + 1)
        if e == 117 {
            code = read_hex4(List.sublist(bytes, { start: i + 2, len: 4 }))
            tail = List.sublist(bytes, { start: i + 8, len: 4 })
            if code >= 55296 and code <= 56319 and at(bytes, i + 6) == 92 and at(bytes, i + 7) == 117 and
                List.len(tail) == 4 and List.all(tail, is_hex) {
                low = read_hex4(tail)
                if low >= 56320 and low <= 57343 {
                    scalar = 65536 + (code - 55296) * 1024 + (low - 56320)
                    unescape(bytes, i + 12, List.concat(out, utf8(scalar)))
                } else {
                    unescape(bytes, i + 6, List.concat(out, utf8(code)))
                }
            } else {
                unescape(bytes, i + 6, List.concat(out, utf8(code)))
            }
        } else {
            plain_byte = if e == 98 { 8 } else if e == 102 { 12 } else if e == 110 { 10 } else if e == 114 { 13 } else if e == 116 { 9 } else { e }
            unescape(bytes, i + 2, List.append(out, plain_byte))
        }
    }
}

read_hex4 : List(U8) -> U32
read_hex4 = |digits| List.fold(digits, 0, |acc, h| acc * 16 + hex_value(h))

hex_value : U8 -> U32
hex_value = |c| if is_digit(c) { U8.to_u32(c - 48) } else if c >= 97 { U8.to_u32(c - 87) } else { U8.to_u32(c - 55) }

## A code point as UTF-8; lone surrogate halves become U+FFFD.
utf8 : U32 -> List(U8)
utf8 = |code| {
    if code < 128 {
        [code.to_u8_wrap()]
    } else if code < 2048 {
        [U32.bitwise_or(192, U32.shr_zf_wrap(code, 6)).to_u8_wrap(), U32.bitwise_or(128, U32.bitwise_and(code, 63)).to_u8_wrap()]
    } else if code >= 55296 and code <= 57343 {
        [239, 191, 189]
    } else if code <= 65535 {
        [U32.bitwise_or(224, U32.shr_zf_wrap(code, 12)).to_u8_wrap(), U32.bitwise_or(128, U32.bitwise_and(U32.shr_zf_wrap(code, 6), 63)).to_u8_wrap(), U32.bitwise_or(128, U32.bitwise_and(code, 63)).to_u8_wrap()]
    } else {
        [
            U32.bitwise_or(240, U32.shr_zf_wrap(code, 18)).to_u8_wrap(),
            U32.bitwise_or(128, U32.bitwise_and(U32.shr_zf_wrap(code, 12), 63)).to_u8_wrap(),
            U32.bitwise_or(128, U32.bitwise_and(U32.shr_zf_wrap(code, 6), 63)).to_u8_wrap(),
            U32.bitwise_or(128, U32.bitwise_and(code, 63)).to_u8_wrap(),
        ]
    }
}

expect JsonText.format("{\"alg\":\"HS256\",\"typ\":\"JWT\"}") == Ok(["{", "  \"alg\": \"HS256\",", "  \"typ\": \"JWT\"", "}"])
expect JsonText.format(" [1, [], {}, [2, {\"a\": null}], true] ") == Ok(["[", "  1,", "  [],", "  {},", "  [", "    2,", "    {", "      \"a\": null", "    }", "  ],", "  true", "]"])
expect JsonText.format("-0.5e+10") == Ok(["-0.5e+10"])
expect JsonText.format("\"a\\u00e9\\n\"") == Ok(["\"a\\u00e9\\n\""])
expect JsonText.format("{\"a\":1,}") == Err({ at: 8, why: "expected a quoted key" })
expect JsonText.format("{\"a\" 1}") == Err({ at: 6, why: "expected a colon" })
expect JsonText.format("[1 2]") == Err({ at: 4, why: "expected a comma or a closing bracket" })
expect JsonText.format("[1]]") == Err({ at: 4, why: "unexpected text after the end" })
expect JsonText.format("{\"a\":") == Err({ at: 6, why: "unexpected end" })
expect JsonText.format("01") == Err({ at: 2, why: "unexpected text after the end" })
expect JsonText.format("1.") == Err({ at: 3, why: "bad number" })
expect JsonText.format("1e") == Err({ at: 3, why: "bad number" })
expect JsonText.format("-") == Err({ at: 2, why: "bad number" })
expect JsonText.format("\"abc") == Err({ at: 5, why: "unterminated string" })
expect JsonText.format("\"\\x\"") == Err({ at: 2, why: "bad escape" })
expect JsonText.format("tru") == Err({ at: 1, why: "unexpected character" })
expect JsonText.format("[1}") == Err({ at: 3, why: "expected a comma or a closing bracket" })
expect JsonText.format("") == Err({ at: 1, why: "unexpected end" })
expect JsonText.members("{\"sub\":\"1234567890\",\"aud\":[\"a\",\"b\"],\"n\":{\"x\":[1]},\"exp\":1893456000}") == [
    { key: "sub", value: "\"1234567890\"" },
    { key: "aud", value: "[\"a\",\"b\"]" },
    { key: "n", value: "{\"x\":[1]}" },
    { key: "exp", value: "1893456000" },
]
expect JsonText.members("[1]") == []
expect JsonText.members("{\"a\":}") == []
expect JsonText.plain("\"caf\\u00e9 \\\"x\\\" \\u4e1c\"") == "café \"x\" 东"
expect JsonText.plain("42") == "42"

expect JsonText.compact(" { \"a\" : 1.50 , \"b\" : [ true , { } , [ ] ] } ") == Ok("{\"a\":1.50,\"b\":[true,{},[]]}")
expect JsonText.compact("{\"a\":1,}") == Err({ at: 8, why: "expected a quoted key" })
expect JsonText.is_valid("{\"ok\":true}") == Bool.True
expect JsonText.is_valid("[1,]") == Bool.False
expect JsonText.member("{\"alg\":\"HS256\",\"exp\":1893456000}", "alg") == Ok("\"HS256\"")
expect JsonText.member("{\"alg\":\"HS256\"}", "missing") == Err(NotFound)
expect JsonText.member("[1,2]", "alg") == Err(NotFound)

expect JsonText.has_member("{\"alg\":\"HS256\",\"exp\":1893456000}", "alg") == Bool.True
expect JsonText.has_member("{\"alg\":\"HS256\"}", "missing") == Bool.False
expect JsonText.member_plain("{\"name\":\"caf\\u00e9\",\"n\":42}", "name") == Ok("café")
expect JsonText.member_plain("{\"name\":\"caf\\u00e9\",\"n\":42}", "n") == Ok("42")
expect JsonText.member_plain("{\"name\":\"caf\\u00e9\"}", "missing") == Err(NotFound)
expect JsonText.keys("{\"b\":1,\"a\":2}") == ["b", "a"]
expect JsonText.keys("[1,2]") == []
expect JsonText.is_object(" { \"a\" : 1 } ") == Bool.True
expect JsonText.is_object("[1, 2]") == Bool.False
expect JsonText.is_object("{\"a\":}") == Bool.False
expect JsonText.is_array(" [ 1 , 2 ] ") == Bool.True
expect JsonText.is_array("{\"a\":1}") == Bool.False
expect JsonText.is_array("[1,]") == Bool.False
expect JsonText.elements("[1, [2, 3], {\"a\": true}, \"ok\"]") == ["1", "[2, 3]", "{\"a\": true}", "\"ok\""]
expect JsonText.elements("[]") == []
expect JsonText.elements("{\"a\":1}") == []
expect JsonText.elements("[1,]") == []
expect JsonText.element("[10, 20, 30]", 1) == Ok("20")
expect JsonText.element("[10, 20]", 2) == Err(NotFound)
expect JsonText.quote("hello") == "\"hello\""
expect JsonText.quote("a\"b\\c\nd\te") == "\"a\\\"b\\\\c\\nd\\te\""
expect JsonText.plain(JsonText.quote("café \"x\"\nline2")) == "café \"x\"\nline2"
expect JsonText.is_valid(JsonText.quote("tab\there")) == Bool.True
expect JsonText.member_count("{}") == Ok(0)
expect JsonText.member_count("{\"a\":1,\"b\":[2,3]}") == Ok(2)
expect JsonText.member_count("[1,2]") == Err(NotAnObject)
expect JsonText.member_count("{\"a\":}") == Err(NotAnObject)
expect JsonText.element_count("[]") == Ok(0)
expect JsonText.element_count("[1, {\"a\":2}, true]") == Ok(3)
expect JsonText.element_count("{\"a\":1}") == Err(NotAnArray)
expect JsonText.element_count("[1,]") == Err(NotAnArray)
expect JsonText.get_path("{\"a\":{\"b\":{\"c\":42}}}", ["a", "b", "c"]) == Ok("42")
expect JsonText.get_path("{\"a\":{\"b\":\"caf\\u00e9\"}}", ["a", "b"]) == Ok("\"caf\\u00e9\"")
expect JsonText.get_path_plain("{\"a\":{\"b\":\"caf\\u00e9\"}}", ["a", "b"]) == Ok("café")
expect JsonText.get_path("{\"a\":1}", ["a", "b"]) == Err(NotFound)
expect JsonText.get_path("{\"a\":1}", []) == Ok("{\"a\":1}")
expect JsonText.get_path("{\"a\":}", []) == Err(NotFound)
expect JsonText.is_string(" \"hello\" ") == Bool.True
expect JsonText.is_string("42") == Bool.False
expect JsonText.is_string("\"unterminated") == Bool.False
expect JsonText.is_null(" null ") == Bool.True
expect JsonText.is_null("false") == Bool.False
expect JsonText.is_bool(" true ") == Bool.True
expect JsonText.is_bool("false") == Bool.True
expect JsonText.is_bool("\"true\"") == Bool.False
expect JsonText.element_plain("[\"caf\\u00e9\", 42]", 0) == Ok("café")
expect JsonText.element_plain("[\"caf\\u00e9\", 42]", 1) == Ok("42")
expect JsonText.element_plain("[\"caf\\u00e9\"]", 2) == Err(NotFound)
expect JsonText.has_path("{\"a\":{\"b\":1}}", ["a", "b"]) == Bool.True
expect JsonText.has_path("{\"a\":{\"b\":1}}", ["a", "c"]) == Bool.False
expect JsonText.has_path("{\"a\":}", []) == Bool.False
