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
}
