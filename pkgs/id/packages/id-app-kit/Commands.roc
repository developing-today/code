import lib.Line
import foundation.Tokens

## Parse a bounded line from a terminal, a text field or a semantic action.
Commands := {}.{
    ## Cap raw UTF-8, including controls, before normalizing input. Reserve
    ## only whole-line actions. The app owns verb matching and argument count.
    parse : Str, U64 -> [TooLong, Reset, Example, Submit(List(Str))]
    parse = |raw, limit| {
        if List.len(Str.to_utf8(raw)) > limit {
            TooLong
        } else {
            text = Str.trim(Line.sanitize(raw))
            if text == "reset" {
                Reset
            } else if text == "example" {
                Example
            } else {
                Submit(Tokens.words(text))
            }
        }
    }

    ## For apps in which missing and empty arguments are equivalent.
    arg : List(Str), U64 -> Str
    arg = |words, index| Tokens.arg(words, index)
}
