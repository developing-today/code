import lib.Line
import foundation.Tokens

## Parse a bounded line from a terminal, a text field or a semantic action.
Commands := {}.{
    multiline_message : Str
    multiline_message = "Enter one command at a time."

    ## Count all raw bytes before normalizing input. Never join lines when
    ## sanitizing pasted text, even if the result would be a valid command.
    read : Str, U64 -> [TooLong, Multiline, Help, Reset, Example, Submit(List(Str))]
    read = |raw, limit| {
        if Str.count_utf8_bytes(raw) > limit {
            TooLong
        } else {
            bytes = Str.to_utf8(raw)
            line = without_terminator(bytes)
            if List.any(line, |b| b == 10 or b == 13) {
                Multiline
            } else {
                match parse_line(Str.from_utf8_lossy(line)) {
                    Reset => Reset
                    Example => Example
                    Submit(["help"]) => Help
                    Submit(["?"]) => Help
                    Submit(words) => Submit(words)
                }
            }
        }
    }

    ## Original API for hosts that already supply a single line. The app
    ## owns help handling. Use read for arbitrary pasted input.
    parse : Str, U64 -> [TooLong, Reset, Example, Submit(List(Str))]
    parse = |raw, limit| {
        if Str.count_utf8_bytes(raw) > limit {
            TooLong
        } else {
            match parse_line(raw) {
                Reset => Reset
                Example => Example
                Submit(words) => Submit(words)
            }
        }
    }

    ## For apps in which missing and empty arguments are equivalent.
    arg : List(Str), U64 -> Str
    arg = |words, index| Tokens.arg(words, index)
}

parse_line : Str -> [Reset, Example, Submit(List(Str))]
parse_line = |line| {
    text = Str.trim(Line.sanitize(line))
    if text == "reset" {
        Reset
    } else if text == "example" {
        Example
    } else {
        Submit(Tokens.words(text))
    }
}

## A host can supply a line with or without its final LF or CRLF.
without_terminator : List(U8) -> List(U8)
without_terminator = |bytes| {
    if (List.last(bytes) ?? 0) == 10 {
        body = List.drop_last(bytes, 1)
        if (List.last(body) ?? 0) == 13 { List.drop_last(body, 1) } else { body }
    } else {
        bytes
    }
}
