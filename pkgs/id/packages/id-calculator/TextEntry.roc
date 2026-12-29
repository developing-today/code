import Fields
import Input
import Presentation

## Pure local command adapter. Token separators are ASCII space, tab, CR
## and LF. No quoting or expression language; operands are single tokens.
TextEntry := {}.{
    Failure := [TooLong, WrongArity(U64)].{}
    Parsed := { operation : Str, left : Str, right : Str }.{}

    ## Maximum accepted UTF-8 byte length for a single command line.
    max_command_bytes : U64
    max_command_bytes = 128

    ## Required whitespace-delimited token count: operation, left, right.
    expected_arity : U64
    expected_arity = 3

    ## Tokenize and validate command length and arity without running evaluation.
    parse : Str -> Try(Parsed, Failure)
    parse = |command| {
        if Str.count_utf8_bytes(command) > max_command_bytes {
            Err(Failure.TooLong)
        } else {
            bytes = List.map(Str.to_utf8(command), |byte|
                if byte == 9 or byte == 10 or byte == 13 { 32 } else { byte })
            pieces = List.keep_if(Str.split_on(Str.from_utf8_lossy(bytes), " "), |piece| piece != "")
            count = List.len(pieces)
            if count != expected_arity {
                Err(Failure.WrongArity(count))
            } else {
                operation = List.get(pieces, 0) ?? ""
                left = List.get(pieces, 1) ?? ""
                right = List.get(pieces, 2) ?? ""
                Ok({ operation, left, right })
            }
        }
    }

    submit : Str -> Try(Presentation.Response, Failure)
    submit = |command| match parse(command) {
        Err(failure) => Err(failure)
        Ok(parsed) => Ok(Presentation.submit(parsed.operation, parsed.left, parsed.right))
    }
}

field_is_same : Input.Failure, Input.Failure -> Bool
field_is_same = |first, second| {
    first.code == second.code and match first.field {
        Absent => match second.field {
            Absent => Bool.True
            Present(_) => Bool.False
        }
        Present(name) => match second.field {
            Absent => Bool.False
            Present(other) => name == other
        }
    }
}

result_is_same : Presentation.Response, Presentation.Response -> Bool
result_is_same = |text, form| {
    text.summary == form.summary and match text.outcome {
        Ok(value) => match form.outcome {
            Ok(other) => value == other
            Err(_) => Bool.False
        }
        Err(problem) => match form.outcome {
            Ok(_) => Bool.False
            Err(other) => field_is_same(problem, other)
        }
    }
}

same_paths : Str, Str, Str, Str -> Bool
same_paths = |command, operation, left, right| {
    form = Fields.submit([
        { name: "right", value: Text(right) },
        { name: "operation", value: Text(operation) },
        { name: "left", value: Text(left) },
    ])
    match TextEntry.submit(command) {
        Err(_) => Bool.False
        Ok(typed_text) => match form {
            Err(_) => Bool.False
            Ok(typed_form) => result_is_same(typed_text, typed_form)
        }
    }
}

expect same_paths(" \tadd\r\n0002  -0\t", "add", " 0002 ", "-0")
expect same_paths("divide -7 3", "divide", "-7", "3")
expect same_paths("divide 0 0", "divide", "0", "0")
expect same_paths("multiply 2 5", "multiply", "2", "5")
expect same_paths("subtract 3 5", "subtract", "3", "5")
expect same_paths("add 1000000000 1", "add", "1000000000", "1")
expect same_paths("add 1 1e2", "add", "1", "1e2")
expect same_paths("add 000000000000000000000000000000000 1", "add", "000000000000000000000000000000000", "1")
expect same_paths("power 1e2 x", "power", "1e2", "x")

expect match TextEntry.submit("divide -7 3") {
    Err(_) => Bool.False
    Ok(response) => match response.outcome {
        Err(_) => Bool.False
        Ok(value) => value == "-2" and response.summary == "Result: -2"
    }
}

expect match TextEntry.submit("add 2") {
    Err(TextEntry.Failure.WrongArity(2)) => Bool.True
    _ => Bool.False
}

expect match TextEntry.submit("add 2 3 4") {
    Err(TextEntry.Failure.WrongArity(4)) => Bool.True
    _ => Bool.False
}

expect match TextEntry.submit(Str.join_with(List.repeat("x", 129), "")) {
    Err(TextEntry.Failure.TooLong) => Bool.True
    _ => Bool.False
}

expect match TextEntry.parse(" \tadd\r\n2  3\t") {
    Ok(parsed) => TextEntry.max_command_bytes == 128
        and TextEntry.expected_arity == 3
        and parsed.operation == "add"
        and parsed.left == "2"
        and parsed.right == "3"
    Err(_) => Bool.False
}

expect match (
    TextEntry.parse("   \t\r\n "),
    TextEntry.parse(Str.join_with(List.repeat("x", 128), "")),
) {
    (Err(TextEntry.Failure.WrongArity(0)), Err(TextEntry.Failure.WrongArity(1))) => Bool.True
    _ => Bool.False
}
