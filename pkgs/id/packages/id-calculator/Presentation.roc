import Input

## Shared pure view for a calculator submission. Future text and form
## adapters can choose layout independently without changing the outcome.
Presentation := {}.{
    Response := { outcome : Try(Str, Input.Failure), summary : Str }.{}

    submit : Str, Str, Str -> Response
    submit = |operation, left, right| {
        outcome = Input.evaluate(operation, left, right)
        summary = match outcome {
            Ok(value) => "Result: ${value}"
            Err(failure) => failure_summary(failure)
        }
        { outcome, summary }
    }
}

failure_summary : Input.Failure -> Str
failure_summary = |failure| {
    prefix = match failure.field {
        Present("left") => "Left operand: "
        Present("right") => "Right operand: "
        _ => ""
    }
    message = match failure.code {
        "invalid_operation" => "Choose add, subtract, multiply, or divide."
        "invalid_operand" => "Enter an ASCII integer."
        "operand_too_long" => "Use at most 32 bytes."
        "operand_out_of_range" => "Enter an integer from -1000000000 through 1000000000."
        "division_by_zero" => "Cannot divide by zero."
        "result_out_of_range" => "Result is outside the integer range -1000000000 through 1000000000."
        _ => "Calculation could not be completed."
    }
    "${prefix}${message}"
}

is_success : Presentation.Response, Str, Str -> Bool
is_success = |response, value, summary| match response.outcome {
    Ok(actual) => actual == value and response.summary == summary
    Err(_) => Bool.False
}

is_failure : Presentation.Response, Str, Str, Str -> Bool
is_failure = |response, code, field, summary| match response.outcome {
    Ok(_) => Bool.False
    Err(actual) => {
        actual_field = match actual.field {
            Absent => ""
            Present(name) => name
        }
        actual.code == code and actual_field == field and response.summary == summary
    }
}

expect {
    first = Presentation.submit("add", "1", "2")
    second = Presentation.submit("divide", "-7", "3")
    is_success(first, "3", "Result: 3") and is_success(second, "-2", "Result: -2")
}

expect is_failure(
    Presentation.submit("add", "1", "1e2"),
    "invalid_operand",
    "right",
    "Right operand: Enter an ASCII integer.",
)

expect is_failure(
    Presentation.submit("add", "-1000000001", "1"),
    "operand_out_of_range",
    "left",
    "Left operand: Enter an integer from -1000000000 through 1000000000.",
)

expect is_failure(
    Presentation.submit("add", "000000000000000000000000000000000", "1"),
    "operand_too_long",
    "left",
    "Left operand: Use at most 32 bytes.",
)

expect is_failure(
    Presentation.submit("divide", "4", "0"),
    "division_by_zero",
    "",
    "Cannot divide by zero.",
)

expect is_failure(
    Presentation.submit("add", "1000000000", "1"),
    "result_out_of_range",
    "",
    "Result is outside the integer range -1000000000 through 1000000000.",
)

expect is_failure(
    Presentation.submit("power", "1", "2"),
    "invalid_operation",
    "",
    "Choose add, subtract, multiply, or divide.",
)
