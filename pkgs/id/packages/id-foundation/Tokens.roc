## Split command lines on ASCII spaces and normalize line endings in imported text.
Tokens := {}.{
    Command := { name : Str, args : List(Str) }.{}

    words : Str -> List(Str)
    words = |text| List.keep_if(Str.split_on(text, " "), |word| word != "")

    arg : List(Str), U64 -> Str
    arg = |args, index| List.get(args, index) ?? ""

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

    ## Split normalized lines and drop blank lines.
    non_empty_lines : Str -> List(Str)
    non_empty_lines = |text| List.keep_if(lines(text), |line| line != "")

    ## Join non-empty tokens with a single ASCII space.
    join_words : List(Str) -> Str
    join_words = |parts| Str.join_with(List.keep_if(parts, |part| part != ""), " ")

    ## Format a parsed command back into canonical single-space text.
    format_command : Command -> Str
    format_command = |cmd| {
        if List.len(cmd.args) == 0 {
            cmd.name
        } else {
            Str.concat(Str.concat(cmd.name, " "), Str.join_with(cmd.args, " "))
        }
    }

    ## Number of arguments carried by a parsed command.
    arg_count : Command -> U64
    arg_count = |cmd| List.len(cmd.args)
}

expect Tokens.non_empty_lines("a\r\n\r\nb\rc\n") == ["a", "b", "c"]
expect Tokens.non_empty_lines("\r\n\n") == []
expect Tokens.join_words(["", "open", "", "notes", ""]) == "open notes"
expect Tokens.format_command({ name: "help", args: [] }) == "help"
expect Tokens.format_command({ name: "add", args: ["milk", "eggs"] }) == "add milk eggs"
expect Tokens.arg_count({ name: "add", args: ["milk", "eggs"] }) == 2
