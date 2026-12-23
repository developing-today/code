## Split command lines on ASCII spaces and normalize line endings in imported text.
Tokens := {}.{
    Command := { name : Str, args : List(Str) }.{}

    words : Str -> List(Str)
    words = |text| List.keep_if(Str.split_on(text, " "), |word| word != "")

    ## Join non-empty words with a single ASCII space.
    join_words : List(Str) -> Str
    join_words = |parts| Str.join_with(List.keep_if(parts, |part| part != ""), " ")

    arg : List(Str), U64 -> Str
    arg = |args, index| List.get(args, index) ?? ""

    ## Number of parsed arguments on a Command.
    arg_count : Command -> U64
    arg_count = |cmd| List.len(cmd.args)

    ## True when a Command carries an argument at `index`.
    has_arg : Command, U64 -> Bool
    has_arg = |cmd, index| index < List.len(cmd.args)

    ## Convenience accessor for `cmd.args` returning "" when out of range.
    arg_at : Command, U64 -> Str
    arg_at = |cmd, index| arg(cmd.args, index)

    ## Trim leading and trailing ASCII space (0x20) bytes while preserving internal spaces and UTF-8.
    trim_ascii_spaces : Str -> Str
    trim_ascii_spaces = |text| {
        bytes = Str.to_utf8(text)
        trimmed = drop_trailing_spaces(drop_leading_spaces(bytes))
        Str.from_utf8_lossy(trimmed)
    }

    command : Str, U64, U64 -> Try(Command, [TooLong, TooManyArguments, EmptyCommand])
    command = |text, max_bytes, max_args| {
        if Str.count_utf8_bytes(text) > max_bytes {
            Err(TooLong)
        } else {
            tokens = words(text)
            match List.first(tokens) {
                Err(_) => Err(EmptyCommand)
                Ok(name) => {
                    args = List.drop_first(tokens, 1)
                    if List.len(args) > max_args { Err(TooManyArguments) }
                    else { Ok({ name, args }) }
                }
            }
        }
    }

    lines : Str -> List(Str)
    lines = |text| {
        lf = Str.join_with(Str.split_on(text, "\r\n"), "\n")
        Str.split_on(Str.join_with(Str.split_on(lf, "\r"), "\n"), "\n")
    }

    ## Split lines across CR, LF, and CRLF while dropping blank or ASCII-space-only lines.
    non_empty_lines : Str -> List(Str)
    non_empty_lines = |text| List.keep_if(lines(text), |line| trim_ascii_spaces(line) != "")
}

drop_leading_spaces : List(U8) -> List(U8)
drop_leading_spaces = |bytes| {
    match List.first(bytes) {
        Ok(32) => drop_leading_spaces(List.drop_first(bytes, 1))
        _ => bytes
    }
}

drop_trailing_spaces : List(U8) -> List(U8)
drop_trailing_spaces = |bytes| {
    match List.last(bytes) {
        Ok(32) => drop_trailing_spaces(List.drop_last(bytes, 1))
        _ => bytes
    }
}

expect Tokens.trim_ascii_spaces("   hello  world   ") == "hello  world"
expect Tokens.trim_ascii_spaces("   ") == ""
expect Tokens.trim_ascii_spaces("café ") == "café"
expect Tokens.join_words(["", "set", "", "rate", "42", ""]) == "set rate 42"
expect Tokens.non_empty_lines("a\r\n   \r\nb\rc\n\n") == ["a", "b", "c"]
expect match Tokens.command("move north 2", 32, 4) {
    Ok(cmd) =>
        Tokens.arg_count(cmd) == 2 and Tokens.has_arg(cmd, 0) and Tokens.has_arg(cmd, 1) and
        !Tokens.has_arg(cmd, 2) and Tokens.arg_at(cmd, 0) == "north" and Tokens.arg_at(cmd, 2) == ""
    Err(_) => Bool.False
}
