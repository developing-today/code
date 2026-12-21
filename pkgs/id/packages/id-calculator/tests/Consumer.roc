import calc.Arithmetic
import calc.Fields
import calc.Presentation
import calc.TextEntry

Consumer := {}.{}

## These signatures must remain usable through the package URL, not merely
## from the Arithmetic module that declares the nominal types.
add : Arithmetic.Operation
add = Arithmetic.Operation.Add

divide : Arithmetic.Operation
divide = Arithmetic.Operation.Divide

zero_error : Try(I64, Arithmetic.ArithmeticError)
zero_error = Arithmetic.eval(divide, 7, 0)

expect match Arithmetic.eval(add, 5, 7) {
    Ok(12) => Bool.True
    _ => Bool.False
}

expect match zero_error {
    Err(Arithmetic.ArithmeticError.DivisionByZero) => Bool.True
    _ => Bool.False
}

view : Presentation.Response
view = Presentation.submit("multiply", "-6", "7")

expect match view.outcome {
    Ok(value) => value == "-42" and view.summary == "Result: -42"
    _ => Bool.False
}

field_submission : Try(Presentation.Response, Fields.ShapeFailure)
field_submission = Fields.submit([
    { name: "right", value: Text("0") },
    { name: "left", value: Text("4") },
    { name: "operation", value: Text("divide") },
])

expect match field_submission {
    Ok(response) => match response.outcome {
        Err(failure) => failure.code == "division_by_zero"
        Ok(_) => Bool.False
    }
    Err(_) => Bool.False
}

submit_text : Str -> Try(Presentation.Response, TextEntry.Failure)
submit_text = |command| TextEntry.submit(command)

expect match submit_text("subtract 3 5") {
    Err(_) => Bool.False
    Ok(response) => match response.outcome {
        Ok(value) => value == "-2" and response.summary == "Result: -2"
        Err(_) => Bool.False
    }
}

fraction_is : Try({ numerator : I64, denominator : U64 }, Arithmetic.ArithmeticError), I64, U64 -> Bool
fraction_is = |result, numerator, denominator| match result {
    Ok(ratio) => ratio.numerator == numerator and ratio.denominator == denominator
    Err(_) => Bool.False
}

expect fraction_is(Arithmetic.divide_exact(42, 56), 3, 4)

expect fraction_is(Arithmetic.divide_exact(7, 0 - 21), 0 - 1, 3) and
    fraction_is(Arithmetic.divide_exact(0 - 7, 0 - 21), 1, 3)

expect fraction_is(Arithmetic.divide_exact(0, 0 - 1000000000), 0, 1)

expect fraction_is(Arithmetic.divide_exact(1000000000, 999999999), 1000000000, 999999999) and
    fraction_is(Arithmetic.divide_exact(0 - 1000000000, 1), 0 - 1000000000, 1)

expect match (Arithmetic.divide_exact(2, 0), Arithmetic.divide_exact(1000000001, 0)) {
    (Err(Arithmetic.ArithmeticError.DivisionByZero), Err(Arithmetic.ArithmeticError.OutOfRange)) => Bool.True
    _ => Bool.False
}

expect match Arithmetic.eval(divide, 7, 3) {
    Ok(2) => fraction_is(Arithmetic.divide_exact(7, 3), 7, 3)
    _ => Bool.False
}
