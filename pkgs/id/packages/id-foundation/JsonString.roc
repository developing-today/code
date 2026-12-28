## Quote text as a JSON string literal. Escapes the quote, backslash, line
## feed, carriage return and tab, and writes other control bytes as \u00xx.
JsonString := {}.{
    ## `text` as a quoted JSON string.
    quote : Str -> Str
    quote = |text| {
        escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
            if b == 34 {
                List.concat(out, [92, 34])
            } else if b == 92 {
                List.concat(out, [92, 92])
            } else if b == 10 {
                List.concat(out, [92, 110])
            } else if b == 13 {
                List.concat(out, [92, 114])
            } else if b == 9 {
                List.concat(out, [92, 116])
            } else if b < 32 {
                List.concat(out, [92, 117, 48, 48, hex_digit(b / 16), hex_digit(b % 16)])
            } else {
                List.append(out, b)
            }
        })
        match Str.from_utf8(List.append(escaped, 34)) {
            Ok(s) => s
            Err(_) => "\"\""
        }
    }

    ## The lowercase ASCII hex digit for a value from 0 to 15.
    hex_digit : U8 -> U8
    hex_digit = |n| if n < 10 { 48 + n } else { 87 + n }
}

expect JsonString.quote("plain") == "\"plain\""
expect JsonString.quote("a\"b\\c") == "\"a\\\"b\\\\c\""
expect JsonString.quote("line\nnext\ttab\r") == "\"line\\nnext\\ttab\\r\""
expect JsonString.quote(Str.from_utf8([1, 31]) ?? "") == "\"\\u0001\\u001f\""
expect JsonString.quote("世界") == "\"世界\""
expect JsonString.hex_digit(0) == 48 and JsonString.hex_digit(15) == 102
