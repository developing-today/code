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

    ## Whether `text` contains no ASCII space-delimited words.
    is_blank : Str -> Bool
    is_blank = |text| List.is_empty(words(text))

    ## Count of ASCII space-delimited words in `text`.
    word_count : Str -> U64
    word_count = |text| List.len(words(text))

    ## Whether `args` contains an element at zero-based `index`.
    has_arg : List(Str), U64 -> Bool
    has_arg = |args, index| index < List.len(args)

    ## Number of parsed arguments on a `Command`.
    arg_count : Command -> U64
    arg_count = |cmd| List.len(cmd.args)

    ## Number of normalized lines in `text` (0 for the empty string).
    line_count : Str -> U64
    line_count = |text| if text == "" { 0 } else { List.len(lines(text)) }
}

expect Tokens.words("  open   world  1 ") == ["open", "world", "1"]
expect Tokens.is_blank("   ")
expect !Tokens.is_blank(" go ")
expect Tokens.word_count("a  b c") == 3
expect Tokens.arg(["x", "y"], 1) == "y"
expect Tokens.arg(["x", "y"], 2) == ""
expect Tokens.has_arg(["x", "y"], 1)
expect !Tokens.has_arg(["x", "y"], 2)
expect Tokens.command("   ", 32, 4) == Err(EmptyCommand)
expect Tokens.command("a b c d", 32, 2) == Err(TooManyArguments)
expect Tokens.command("toolong", 3, 2) == Err(TooLong)
expect match Tokens.command("move north 2", 32, 4) {
    Ok(cmd) => cmd.name == "move" and Tokens.arg_count(cmd) == 2 and Tokens.arg(cmd.args, 0) == "north"
    Err(_) => Bool.False
}
expect Tokens.lines("a\r\nb\rc\nd") == ["a", "b", "c", "d"]
expect Tokens.line_count("") == 0
expect Tokens.line_count("a\r\nb") == 2
