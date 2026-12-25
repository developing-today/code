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

    ## True when text contains no non-space tokens.
    is_blank : Str -> Bool
    is_blank = |text| List.is_empty(words(text))

    ## First ASCII-space token, or Err(Empty) when blank.
    first_word : Str -> Try(Str, [Empty])
    first_word = |text| match List.first(words(text)) {
        Ok(word) => Ok(word)
        Err(_) => Err(Empty)
    }

    ## Number of normalized lines in text (0 for the empty string).
    line_count : Str -> U64
    line_count = |text| if text == "" { 0 } else { List.len(lines(text)) }

    ## Number of non-empty normalized lines in text.
    non_empty_line_count : Str -> U64
    non_empty_line_count = |text| List.len(non_empty_lines(text))

    ## True when a parsed command carries an argument equal to `needle`.
    has_arg : Command, Str -> Bool
    has_arg = |cmd, needle| !List.all(cmd.args, |item| item != needle)

    ## Number of non-empty ASCII-space tokens in `text`.
    word_count : Str -> U64
    word_count = |text| List.len(words(text))

    ## Last ASCII-space token, or Err(Empty) when blank.
    last_word : Str -> Try(Str, [Empty])
    last_word = |text| match List.last(words(text)) {
        Ok(word) => Ok(word)
        Err(_) => Err(Empty)
    }

    ## Collapse runs of ASCII spaces into single spaces and drop leading/trailing ASCII spaces.
    normalize_whitespace : Str -> Str
    normalize_whitespace = |text| join_words(words(text))

    ## Append a single argument to a parsed command.
    with_arg : Command, Str -> Command
    with_arg = |cmd, extra| { ..cmd, args: List.append(cmd.args, extra) }
}

expect Tokens.non_empty_lines("a\r\n\r\nb\rc\n") == ["a", "b", "c"]
expect Tokens.non_empty_lines("\r\n\n") == []
expect Tokens.join_words(["", "open", "", "notes", ""]) == "open notes"
expect Tokens.format_command({ name: "help", args: [] }) == "help"
expect Tokens.format_command({ name: "add", args: ["milk", "eggs"] }) == "add milk eggs"
expect Tokens.arg_count({ name: "add", args: ["milk", "eggs"] }) == 2
expect Tokens.is_blank("") == Bool.True
expect Tokens.is_blank("   ") == Bool.True
expect Tokens.is_blank("  open ") == Bool.False
expect Tokens.first_word("  open notes ") == Ok("open")
expect Tokens.first_word("   ") == Err(Empty)
expect Tokens.line_count("") == 0
expect Tokens.line_count("a\r\nb\rc") == 3
expect Tokens.non_empty_line_count("a\r\n\r\nb\n") == 2
expect Tokens.has_arg({ name: "add", args: ["milk", "eggs"] }, "eggs") == Bool.True
expect Tokens.has_arg({ name: "add", args: ["milk", "eggs"] }, "bread") == Bool.False
expect Tokens.word_count("") == 0
expect Tokens.word_count("  open   notes  now ") == 3
expect Tokens.last_word("  open notes ") == Ok("notes")
expect Tokens.last_word("   ") == Err(Empty)
expect Tokens.normalize_whitespace("  open   notes  ") == "open notes"
expect Tokens.normalize_whitespace("   ") == ""
expect Tokens.with_arg({ name: "add", args: ["milk"] }, "eggs") == { name: "add", args: ["milk", "eggs"] }
